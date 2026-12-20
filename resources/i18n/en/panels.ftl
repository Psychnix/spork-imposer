# SPDX-License-Identifier: GPL-3.0-or-later
# Panels of the core group (docs/specs/ui/panels-core.md): Sources, Pages, Page preview.
# Keys: panel-<id>-… (the titles are in ui.ftl).

# --- Sources (2) ---
panel-sources-summary =
    { $sources ->
        [one] 1 source
       *[other] { $sources } sources
    } · { $pages ->
        [one] 1 page
       *[other] { $pages } pages
    }
panel-sources-summary-missing-one = · { $count } missing
panel-sources-summary-missing-other = · { $count } missing
panel-sources-summary-changed = · { $count } changed
panel-sources-empty = No sources yet. Drop a PDF or an image here or add sources.
panel-sources-add = Add sources
panel-sources-check = Check links
panel-sources-col-status = State
panel-sources-col-file = File
panel-sources-col-kind = Kind
panel-sources-col-pages = Pages
panel-sources-col-sizes = Sizes
panel-sources-col-colours = Colours
panel-sources-col-pdfx = PDF/X
panel-sources-col-fonts = Fonts
panel-sources-col-issues = Findings
panel-sources-status-ok = ✓ ok
panel-sources-status-missing = ✗ missing
panel-sources-status-changed = ↻ changed
panel-sources-kind-pdf = PDF
panel-sources-kind-image = Image { $format }, { $width } × { $height } px, { $dpi } dpi
panel-sources-kind-image-fallback = Image { $format }, { $width } × { $height } px, { $dpi } dpi (fallback)
panel-sources-size-count = { $size } ({ $count })
panel-sources-colour-cmyk = CMYK
panel-sources-colour-rgb = RGB
panel-sources-colour-gray = Gray
panel-sources-colour-lab = Lab
panel-sources-colour-devicen = DeviceN
panel-sources-colour-other = other
panel-sources-no-analysis = Analysing …
panel-sources-unavailable = –
panel-sources-fonts-unembedded = ⚠ { $count }
panel-sources-fonts-tooltip = Not embedded: { $names }
panel-sources-fonts-ok = ✓
panel-sources-pdfx-tooltip = Output condition: { $condition }
panel-sources-issues-error = ✗ { $count }
panel-sources-issues-warning = ⚠ { $count }
panel-sources-issues-info = • { $count }
panel-sources-issues-none = –
panel-sources-tooltip-path = Path: { $path }
panel-sources-tooltip-relative = Relative: { $path }
panel-sources-tooltip-size = Size: { $size }
panel-sources-row-name = { $file }, { $state }, { $pages } pages, { $issues }
panel-sources-row-issues-none = no findings
panel-sources-row-issues-some = { $count } findings
panel-sources-details = Advanced
panel-sources-detail-dpi = Fallback resolution
panel-sources-detail-dpi-hint = 300 dpi when empty
panel-sources-detail-layers = Layers
panel-sources-detail-repairs = Repairs
panel-sources-detail-encryption = Encryption
panel-sources-encrypted-user = Password to open
panel-sources-encrypted-owner = Restrictions only
panel-sources-encrypted-none = None
panel-sources-menu-show-pages = Show pages
panel-sources-menu-relink = Relink …
panel-sources-menu-reload = Reload
panel-sources-menu-replace = Replace …
panel-sources-menu-reveal = Show in folder
panel-sources-menu-open = Open in default application
panel-sources-menu-remove = Remove
panel-sources-relink-label = New file for { $file }
panel-sources-relink-hint = Path of the file
panel-sources-relink-apply = Relink
panel-sources-relink-cancel = Cancel
panel-sources-password-label = Password for { $file }
panel-sources-password-remember = Remember in the key store
panel-sources-password-apply = Open
panel-sources-analysing = Analysis running
panel-sources-cancel = Cancel

panel-pages-loading = Loading pages …
panel-pages-loading-hint = The pages are not fully loaded yet. Try again in a moment.
panel-pages-locked = Pages can only be reordered without grouping or grouped by part.
panel-pages-grid = Grid
panel-pages-list = List
panel-pages-size = Preview size
panel-pages-group = Group by
panel-pages-group-none = None
panel-pages-group-part = By part
panel-pages-group-source = By source
panel-pages-group-format = By format
panel-pages-filter = Filter
panel-pages-filter-all = All
panel-pages-filter-unused = Unused
panel-pages-filter-findings = With findings
panel-pages-filter-source = Source
panel-pages-filter-format = Format
panel-pages-filter-empty = No pages for this filter.
panel-pages-filter-reset = Reset filter
panel-pages-empty = No pages yet. Drop a PDF here or add pages.
panel-pages-range = Range
panel-pages-range-hint = Range, e.g. 1-8, even, 1, n
panel-pages-range-count = { $count } pages
panel-pages-range-error = At { $from }–{ $to }: { $message }
panel-pages-cancel = Cancel
panel-pages-drag = { $count } pages
panel-pages-group-title-one = { $name } · { $count } page
panel-pages-group-title-other = { $name } · { $count } pages
panel-pages-group-no-part = No part
panel-pages-group-no-file = Blank pages and placeholders
panel-pages-group-no-format = Format unknown
panel-pages-tile-source = { $file } · p. { $page }
panel-pages-tile-blank = Blank
panel-pages-tile-placeholder = Placeholder { $size }
panel-pages-tile-name-loading = Page { $number } in the job, loading
panel-pages-tile-name-content = Page { $number } in the job, source page { $page } from { $file }
panel-pages-tile-name-blank = Page { $number } in the job, blank
panel-pages-tile-name-placeholder = Page { $number } in the job, placeholder
panel-pages-tile-finding-error = , error: { $text }
panel-pages-tile-finding-warning = , warning: { $text }
panel-pages-tile-finding-info = , note: { $text }
panel-pages-badge-blank = blank
panel-pages-badge-placeholder = placeholder
panel-pages-badge-no-bleed = no bleed
panel-pages-badge-bleed-generated = bleed generated
panel-pages-badge-rotated = rotated
panel-pages-badge-mirrored = mirrored
panel-pages-badge-scaled = scaled
panel-pages-badge-spread-half = spread half
panel-pages-badge-copies = { $count } copies
panel-pages-badge-not-output = not output
panel-pages-badge-unused = unused
panel-pages-menu-show = Show page
panel-pages-menu-select = Select
panel-pages-menu-move-to = Move to …
panel-pages-select-even = Even pages
panel-pages-select-odd = Odd pages
panel-pages-select-first-half = First half
panel-pages-select-second-half = Second half
panel-pages-select-ends = First and last page
panel-pages-select-every = Every … page
panel-pages-select-go = Select
panel-pages-move-to = Target position
panel-pages-move-to-field = Target position (1–{ $count })
panel-pages-move-to-go = Move

# Page preview (spec panels-core.md 3.9)
panel-preview-empty = Select a page to see it here.
panel-preview-loading = Loading the page …
panel-preview-gone = The page is no longer in the job.
panel-preview-no-image = Page image unavailable
panel-preview-name = Page { $number }, { $format }
panel-preview-name-blank = Blank page { $number }
panel-preview-name-placeholder = Placeholder page { $number }, { $format }
panel-preview-name-empty-slot = Empty slot, { $format }
panel-preview-box-media = MediaBox
panel-preview-box-crop = CropBox
panel-preview-box-bleed = BleedBox
panel-preview-box-trim = TrimBox
panel-preview-box-content = Content area
panel-preview-box-size = { $box }: { $size }
panel-preview-box-not-set = The file does not define this box.
panel-preview-open-inspector = Double-click: page boxes in the Inspector

# Sheet strip (spec panels-core.md 4)
panel-sheets-filter-all = All
panel-sheets-filter-findings = With findings
panel-sheets-group-layout = By layout
panel-sheets-group-part = By part
panel-sheets-group-none = Not grouped
panel-sheets-size-small = S
panel-sheets-size-medium = M
panel-sheets-size-large = L
panel-sheets-list = Sheets
panel-sheets-jump = Sheet number
panel-sheets-of-total = of { $total }
panel-sheets-previous = Previous sheet
panel-sheets-next = Next sheet
panel-sheets-group-header = { $name } · { $count ->
    [one] one sheet
   *[other] { $count } sheets
}
panel-sheets-group-unnamed = Sheets
panel-sheets-number = Sheet { $number }
panel-sheets-copies = × { $count }
panel-sheets-variable = variable
panel-sheets-same-form = same form
panel-sheets-name = Sheet { $number } of { $total }
panel-sheets-name-copies = { $count } copies
panel-sheets-name-errors = { $count ->
    [one] one error
   *[other] { $count } errors
}
panel-sheets-name-warnings = { $count ->
    [one] one warning
   *[other] { $count } warnings
}
panel-sheets-name-info = { $count ->
    [one] one note
   *[other] { $count } notes
}
panel-sheets-empty = No sheets yet. Create a layout or get layout suggestions.
panel-sheets-empty-filter = No sheets with findings.
panel-sheets-menu-export = Output only these sheets
panel-sheets-export-later = Outputting a selection of sheets comes with the output panel.
panel-sheets-stale = Updating …

# Structure
panel-structure-loading = Loading …
panel-structure-empty = No parts and layouts yet.
panel-structure-list = Structure of the job
panel-structure-job = Job { $name }
panel-structure-product = Product { $name }
panel-structure-part = { $name } · { $pages ->
    [one] 1 page
   *[other] { $pages } pages
}
panel-structure-shared = Layouts for several parts
panel-structure-layout = Layout { $name }
panel-structure-sheet = Sheet { $number } · { $style }
panel-structure-style-simplex = Simplex
panel-structure-style-work-and-back = Sheetwise
panel-structure-style-work-and-turn = Work and turn
panel-structure-style-work-and-tumble = Work and tumble
panel-structure-style-perfecting = Perfecting
panel-structure-style-work-and-twist = Work and twist
panel-structure-side-front = Front
panel-structure-side-back = Back
panel-structure-slot = Slot { $number } · Page { $page }
panel-structure-slot-empty = Slot { $number } · empty
panel-structure-marks = Marks
panel-structure-mark = { $name } · { $kind }
panel-structure-mark-library = Mark { $number } · from the library
panel-structure-name-place = { $side } of sheet { $sheet }
panel-structure-name-slot = Slot { $number }, page { $page }, { $place }
panel-structure-name-slot-empty = Slot { $number }, empty, { $place }
panel-structure-name-side = { $side } of sheet { $sheet }
panel-structure-state-locked = locked
panel-structure-state-hidden = hidden
panel-structure-hide = Show or hide on the canvas
panel-structure-lock = Lock or unlock on the canvas
panel-structure-menu-select = Select
panel-structure-menu-show = Show
panel-structure-menu-hide = Hide
panel-structure-menu-show-item = Show again
panel-structure-menu-lock = Lock
panel-structure-menu-unlock = Unlock
panel-structure-menu-rename = Rename

panel-history-loading = Loading…
panel-history-list = History of the job
panel-history-name = Step { $number } of { $total }: { $text }
panel-history-state-current = current
panel-history-state-undone = undone
panel-history-dropped = { $count ->
    [one] 1 older step dropped
   *[other] { $count } older steps dropped
}
panel-history-dropped-link = Limit the history
panel-history-locked = The history is locked while an input is in progress.
panel-history-values = Values of the last step
panel-history-values-stale = The history is being reloaded.
panel-history-field-trim-head = Head trim
panel-history-field-trim-foot = Foot trim
panel-history-field-trim-face = Face trim
panel-history-field-spine = Spine gap
panel-history-field-milling = Milling margin
panel-history-field-lip = Lip
panel-history-field-cut-gutter-h = Horizontal cut gutter
panel-history-field-cut-gutter-v = Vertical cut gutter
panel-history-field-gripper = Gripper margin
panel-history-field-name = Name
panel-history-field-job-name = Job name
panel-history-field-scale = Scale
panel-history-field-to = Target position
panel-history-field-offset-x = Horizontal offset
panel-history-field-offset-y = Vertical offset
panel-history-field-rotation = Rotation
panel-history-field-hidden = Hidden

panel-inspector-loading = Loading …
panel-inspector-later = The fields of this context come in a later part of the inspector.
panel-inspector-pin = Keep this tab
panel-inspector-unpin = Follow the selection again
panel-inspector-objects = ({ $count } objects)
panel-inspector-tab-job = Job
panel-inspector-tab-product = Product
panel-inspector-tab-part = Part
panel-inspector-tab-layout = Layout
panel-inspector-tab-sheet = Sheet
panel-inspector-tab-slot = Slot
panel-inspector-tab-page = Page
panel-inspector-tab-mark = Mark
panel-inspector-tab-output = Output
panel-inspector-none-job = No job
panel-inspector-none-product = No product selected
panel-inspector-none-part = No part selected
panel-inspector-none-layout = No layout selected
panel-inspector-none-sheet = No sheet selected
panel-inspector-none-slot = No slot selected
panel-inspector-none-page = No page selected
panel-inspector-none-mark = No mark selected
panel-inspector-none-output = No output
panel-inspector-crumb-sheet = Sheet { $n }
panel-inspector-crumb-front = Front
panel-inspector-crumb-back = Back
panel-inspector-crumb-slot = Slot { $n }
panel-inspector-crumb-page = Page { $n }
panel-inspector-section-job-meta = Job data
panel-inspector-section-job-parts = Parts
panel-inspector-section-job-layouts = Layouts
panel-inspector-section-job-data = Variable data
panel-inspector-section-product-product = Product
panel-inspector-section-product-binding = Binding
panel-inspector-section-part-part = Part
panel-inspector-section-part-cover = Cover
panel-inspector-section-page-source = Content
panel-inspector-section-page-boxes = Boxes
panel-inspector-section-page-position = Position
panel-inspector-section-page-bleed = Bleed
panel-inspector-bleed-mirror = Generate bleed (mirror)
panel-inspector-section-page-output = Output
panel-inspector-section-layout-press = Press
panel-inspector-section-layout-paper = Paper
panel-inspector-section-layout-sheet = Sheet
panel-inspector-section-slot-manual = Free montage
panel-inspector-section-slot-override = Manual change
panel-inspector-slot-content-title = Content
panel-inspector-slot-position-title = Position
panel-inspector-slot-content = Page { $folio } · source page { $page }
panel-inspector-slot-content-blank = Page { $folio } · blank
panel-inspector-slot-empty = Empty
panel-inspector-slot-position = x { $x } · y { $y } · width { $w } · height { $h }
panel-inspector-slot-clear-override = Remove manual change
panel-inspector-slot-page-note = The alignment and scale of the page apply wherever the page is placed; they are on the Page tab.
panel-inspector-slot-open-page = Open page
panel-inspector-advanced = Advanced
panel-inspector-findings = Findings
panel-inspector-data-none = No data source
panel-inspector-data-open = Open variable data
panel-inspector-part-row = { $name } · { $kind } · { $pages } pages
panel-inspector-part-remove = Remove part { $name }
panel-inspector-part-add = Add part
panel-inspector-part-add-pick = Select a product first
panel-inspector-layouts-none = No layouts yet
panel-inspector-layout-row = { $name } · { $kind } · { $parts } parts · { $sheets } sheets · { $pages } pages
panel-inspector-layout-up = Move layout { $name } up
panel-inspector-layout-down = Move layout { $name } down
panel-inspector-layout-duplicate = Copy layout { $name }
panel-inspector-layout-remove = Remove layout { $name }
panel-inspector-layout-add = New layout
panel-inspector-layout-split = One layout per size
panel-inspector-cover-needs-pages = The part has no pages yet; add pages first.

## Quick start (docs/specs/ui/panels-core.md 11)

quickstart-drop = Drop a PDF here or choose a file
quickstart-drop-hint = The pages go into a new job; the next steps ask what is to be produced.
quickstart-new = New
quickstart-open = Open…
quickstart-path-hint = Path of a PDF or image
quickstart-path-add = Add file
quickstart-loading = Reading the job…
quickstart-read-only = The quick start needs a job that can be edited.
quickstart-step = { $number } { $name }
quickstart-step-source = Source
quickstart-step-product = Product
quickstart-step-layout = Layout
quickstart-step-name = Step { $number } of 3, { $name }, { $state }
quickstart-step-current = current
quickstart-step-other = not current
quickstart-step-reached = reached, click to show
quickstart-bleed-yes = with bleed
quickstart-bleed-no = no bleed
quickstart-choose = Choose file…
quickstart-has-product = This job has a product already. Go on in the imposition workspace.
quickstart-to-imposition = Go to imposition
quickstart-source-line = { $name } · { $pages } pages · { $size } · { $bleed } · { $colours }
quickstart-source-line-loading = { $name } · { $pages } pages · checking…
quickstart-analysing = Checking files…
quickstart-next = Next
quickstart-back = Back
quickstart-product-title = What do you want to produce?
quickstart-suggested = Suggested from page count and format
quickstart-card-later = Not available yet
quickstart-card-folded-pages = A folded flyer takes 4, 6 or 8 pages
quickstart-blank-pages = Blank pages will be added.
quickstart-product-line = Finished size { $size } · { $pages } pages
quickstart-press-line = Press: { $press } · Paper: { $paper } (from the settings)
quickstart-making = Making the product…
quickstart-default-layout = Make a default layout
quickstart-default-layout-hint = The auto-planning has no suggestion for this product. A default layout can be changed afterwards.
quickstart-layout-made = The layout is made. Open the imposition to see the sheets.
quickstart-done = Done
quickstart-card-brochure = Brochure (saddle stitch)
quickstart-card-brochure-hint = Folded and stapled
quickstart-card-book = Book or catalogue (perfect bound)
quickstart-card-book-hint = Signatures, glued spine
quickstart-card-folded = Folded flyer
quickstart-card-folded-hint = 4, 6 or 8 pages
quickstart-card-cards = Business cards, ganged
quickstart-card-cards-hint = Many up on one sheet
quickstart-card-labels = Labels, stickers
quickstart-card-labels-hint = With cutter marks
quickstart-card-tickets = Numbered tickets
quickstart-card-tickets-hint = Cut and stack
quickstart-card-poster = Poster, tiles
quickstart-card-poster-hint = Large format in tiles
quickstart-card-calendar = Calendar
quickstart-card-calendar-hint = Head bound
quickstart-card-gang = Gang run
quickstart-card-gang-hint = Several jobs on one sheet
quickstart-card-free = Free mounting
quickstart-card-free-hint = Place pages by hand
quickstart-card-template = Template…
quickstart-card-template-hint = From the library

## Layout suggestions (docs/specs/ui/panels-core.md 10)

panel-suggestions-recompute = Recompute
panel-suggestions-cancel = Cancel
panel-suggestions-cancelled = The computation was cancelled.
panel-suggestions-failed = The computation failed.
panel-suggestions-outdated = Outdated – recomputing
panel-suggestions-apply = Use layout
panel-suggestions-no-part = The job has no part to plan yet.

panel-inspector-section-layout-general = General
panel-inspector-section-layout-signature = Folded sheets
panel-inspector-section-layout-cell = Cell
panel-inspector-section-layout-grid = Grid
panel-inspector-section-layout-cutstack = Cut and stack
panel-inspector-section-layout-nup = N-up
panel-inspector-section-layout-gang = Ganged form
panel-inspector-section-layout-manual = Free montage
panel-inspector-section-layout-gutters = Gutters
panel-inspector-section-layout-alignment = Block alignment
panel-inspector-section-layout-creep = Creep
panel-inspector-section-layout-assignment = Page assignment

## Checks (panels-core.md 8)
panel-issues-loading = Loading …
panel-issues-empty = No findings.
panel-issues-none-shown = The filter hides every finding.
panel-issues-count-errors = { $count ->
    [one] 1 error
   *[other] { $count } errors
}
panel-issues-count-warnings = { $count ->
    [one] 1 warning
   *[other] { $count } warnings
}
panel-issues-count-infos = { $count ->
    [one] 1 hint
   *[other] { $count } hints
}
panel-issues-hidden = { $count } hidden
panel-issues-check = Check
panel-issues-check-before-export = Check before export
panel-issues-search = Search (text, code)
panel-issues-current-sheet = Current sheet only
panel-issues-sources-and-pages = Sources and pages only
panel-issues-group = Group
panel-issues-group-none = No groups
panel-issues-group-severity = By severity
panel-issues-group-code = By code
panel-issues-group-place = By place
panel-issues-severity-error = Error
panel-issues-severity-warning = Warning
panel-issues-severity-info = Hint
panel-issues-severity-off = Off
panel-issues-severity-default = Default
panel-issues-severity-of = Severity of { $code }
panel-issues-jump = Go to
panel-issues-fix = Fix
panel-issues-gone = This place no longer exists
panel-issues-path-job = Job
panel-issues-path-source = Source { $file }
panel-issues-path-page = Page { $number } ({ $file } p. { $page })
panel-issues-path-page-blank = Page { $number } (blank)
panel-issues-path-page-unknown = Page
panel-issues-path-product = Product
panel-issues-path-part = Part
panel-issues-path-layout = Layout
panel-issues-path-sheet = Sheet { $number }
panel-issues-path-front = Front
panel-issues-path-back = Back
panel-issues-path-slot = Slot { $number }
panel-issues-path-mark = Mark { $name }
panel-issues-path-mark-number = Mark { $number }
panel-issues-path-mark-unknown = Mark
panel-issues-place-job = Job
panel-issues-place-source = Sources
panel-issues-place-page = Pages
panel-issues-place-product = Products
panel-issues-place-part = Parts
panel-issues-place-layout = Layouts
panel-issues-place-sheet = Sheets
panel-issues-place-slot = Slots
panel-issues-place-mark = Marks
panel-issues-place-field = Fields

panel-library-tab-templates = Templates
panel-library-tab-presses = Presses
panel-library-tab-papers = Papers
panel-library-tab-sheet-formats = Sheet formats
panel-library-tab-fold-schemes = Fold schemes
panel-library-tab-marks = Marks
panel-library-tab-mark-sets = Mark sets
panel-library-tab-output-profiles = Output profiles
panel-library-kind-press = Press
panel-library-kind-paper = Paper
panel-library-kind-sheet-format = Sheet format
panel-library-kind-fold-scheme = Fold scheme
panel-library-kind-mark = Mark
panel-library-kind-mark-set = Mark set
panel-library-kind-output-profile = Output profile
panel-library-layer = Layer
panel-library-layer-all = All layers
panel-library-layer-builtin = Built-in
panel-library-layer-team = Team { $n }
panel-library-layer-teams = Team
panel-library-layer-user = User
panel-library-search = Search (id or name)
panel-library-favourites = Favourites
panel-library-favourite = Favourite
panel-library-favourite-of = Favourite: { $name }
panel-library-hidden = hidden
panel-library-hidden-by = Hidden by the entry in the { $layer } layer; its own values can’t be read here.
panel-library-import = Import …
panel-library-export = Export …
panel-library-apply = Apply
panel-library-duplicate = Duplicate
panel-library-edit = Edit
panel-library-delete = Delete
panel-library-cancel = Cancel
panel-library-save = Save
panel-library-loading = Loading …
panel-library-empty = No entries.
panel-library-no-match = No entries for “{ $query }”.
panel-library-choose = Choose an entry.
panel-library-not-here = Not applicable here.
panel-library-already = The job has it already.
panel-library-drag-mark = Drag a mark onto the sheet to place it.
panel-library-no-job = No job is open.
panel-library-read-only = The job is read-only.
panel-library-copy-name = { $name } (copy)
panel-library-saved = Saved { $name }.
panel-library-deleted = Deleted { $name }.
panel-library-deleted-revealed = Deleted { $name }; { $other } ({ $layer }) applies now.
panel-library-delete-title = Delete { $name }?
panel-library-delete-text = This cannot be undone.
panel-library-editor-title = Edit { $name }
panel-library-editor-invalid = The values do not fit: { $reason }
panel-library-not-saved = Not saved; the values stay for another try.
panel-gallery-mode-new = New
panel-gallery-mode-apply = Apply
panel-gallery-empty = The library has no templates.
panel-gallery-choose = Choose a template.
panel-gallery-parameters = { $n ->
    [one] 1 parameter
   *[other] { $n } parameters
}
panel-gallery-auto-layout = plans automatically
panel-gallery-files = Files
panel-gallery-path-hint = Path of a PDF or image file
panel-gallery-add-file = Add
panel-gallery-remove-file = Remove { $file }
panel-gallery-create = Create job
panel-gallery-apply = Apply to this job
panel-gallery-busy = Running …
panel-gallery-created = Job created.
panel-gallery-applied = Template applied.
panel-save-template-title = Save template
panel-save-template-id = ID
panel-save-template-name = Name
panel-save-template-parameters = Parameters
panel-save-template-no-parameters = No fields are shared. In the inspector, choose "Share" in the context menu of a field.
panel-save-template-remove = Remove parameter
panel-save-template-remove-binding = Remove binding { $binding }
panel-save-template-bad-id = The ID consists of lower-case letters, digits, dot, hyphen and underscore and starts with a letter or a digit.
panel-save-template-no-name = The template needs a name.
panel-save-template-saved = Saved template { $name }:
template-column-name = Name
template-column-label = Label
template-column-kind = Kind
template-column-default = Default
template-column-min = Min
template-column-max = Max
template-column-choices = Choices
template-column-bindings = Bindings
template-kind-length = Length
template-kind-number = Number
template-kind-integer = Whole number
template-kind-text = Text
template-kind-bool = Yes/no
template-kind-choice = Choice
template-kind-asset = Library entry
template-invalid-length = { $field }: enter a length such as 3mm.
template-invalid-number = { $field }: enter a number.
template-invalid-integer = { $field }: enter a whole number.
template-invalid-below = { $field }: at least { $limit }.
template-invalid-above = { $field }: at most { $limit }.
template-invalid-choice = { $field }: choose one of the entries.
template-invalid-name = { $field }: the name starts with a lower-case letter and holds only a–z, 0–9 and _.
template-invalid-twice = { $field }: another parameter has this name.
template-invalid-unbound = { $field }: the parameter writes to no field.
panel-inspector-share = Share
panel-inspector-share-to = Add to parameter { $name }
panel-inspector-unshare = Stop sharing
panel-inspector-parameter = Parameter { $name }
