# SPDX-License-Identifier: GPL-3.0-or-later
# Status bar hints of the canvas (spec canvas 8.3). Ids start with "canvas-hint-".

canvas-hint-select = Click selects, drag moves, Shift adds, Ctrl toggles
canvas-hint-slot = Drag moves the slot, Ctrl without snapping, arrow keys in small steps
canvas-hint-gutter = Drag changes the gutter, Alt splits it between both sides
canvas-hint-gutter-fixed = This gutter follows from other values; change it in the inspector
canvas-hint-block = Drag moves the block on the sheet
canvas-hint-mark = Drag moves the mark, its anchor stays
canvas-hint-mark-inspector = This mark hangs on slots, spine or lines; move it in the inspector
canvas-hint-guide = Drag moves the guide, drop it on a ruler to delete it
canvas-hint-ruler = Drag into the sheet to add a guide
canvas-hint-pan = Drag moves the view
canvas-hint-zoom = Click zooms in, Alt+click zooms out, drag fits a rectangle
canvas-hint-measure = Drag measures distance and angle
canvas-hint-assign = Drag a slot onto another to swap their pages
canvas-hint-assign-impossible = Pages cannot be assigned in this layout
canvas-hint-grid = Drag the grip to add or remove columns or rows
canvas-hint-stale = The job changed; the gesture was cancelled
canvas-hint-failed = The last value is invalid and was not applied
canvas-hint-place-mark = Click places a mark where the pointer is, anchored to the ninth you click in
canvas-hint-place-text = Click places a text where the pointer is, anchored to the ninth you click in
canvas-hint-place-guide = Drag from the sheet to add a guide; Shift turns its direction; a click adds one at the pointer

# Placeholders and errors of the tile service (spec canvas 3.5).
canvas-placeholder = Placeholder
canvas-source-missing = Source missing
canvas-render-failed = Page { $page } of { $file } could not be rendered
canvas-render-unavailable = Page images unavailable

# Folio and source page at the foot of a page (spec canvas 4.1).
canvas-folio-source = { $folio } · { $file } p. { $page }

# Modes of the surface and the empty state (spec canvas 2).
canvas-no-sheet = No sheet to show
canvas-mode-sheet = Sheet
canvas-mode-overview = Overview
canvas-mode-reader = Reader spreads
canvas-mode-scheme = Scheme
canvas-mode-output-preview = Output preview
canvas-mode-separations = Separations
canvas-overview-cell = { $number } · { $part }
canvas-no-pages = No pages to show
canvas-render-failed-short = Page cannot be shown

# Header line of the canvas (spec canvas 1).
canvas-header-sheet = Sheet
canvas-header-sheet-previous = Previous sheet
canvas-header-sheet-next = Next sheet
canvas-header-sheet-number = Sheet number; Enter shows it
canvas-header-total = / { $total }
canvas-header-sides = Sides
canvas-side-front = Front
canvas-side-back = Back
canvas-side-side-by-side = Side by side
canvas-side-see-through = See-through
canvas-header-mode = View mode
canvas-header-zoom = Zoom in percent; Enter applies it
canvas-header-zoom-list = Zoom steps
canvas-zoom-fit = Fit
canvas-zoom-selection = Fit selection
canvas-header-preset = Overlays
canvas-preset-minimal = Minimal
canvas-preset-standard = Standard
canvas-preset-all = All
canvas-preset-custom = Custom
canvas-header-part = { $part } · { $layout }
canvas-preview-accuracy = Geometry exact · colour approximate
canvas-preview-failed = Preview unavailable
canvas-separations-unavailable = Separations need the optional separations worker

# Tool options (spec canvas 6).
canvas-options-hand = Hold the space bar to switch to the hand temporarily
canvas-options-assign = Drag pages from the pages panel onto slots; a slot dropped on a slot swaps them
canvas-snap-guides = Guides
canvas-snap-slots = Slots
canvas-snap-paper = Paper
canvas-snap-centres = Centres
canvas-snap-printable = Printable area
canvas-snap-tolerance = Tolerance (px)
canvas-push-neighbours = Push neighbours
canvas-selection-count = Selected slots: { $count }
canvas-zoom-actual = 100 %
canvas-reference = Anchor to
canvas-reference-sheet = Sheet
canvas-reference-plate = Plate
canvas-reference-printable = Printable area
canvas-reference-block = Block
canvas-mark-kind = Mark kind
canvas-text = Text
canvas-text-size = Size (pt)
canvas-guide-direction = Direction
canvas-guide-vertical = Vertical
canvas-guide-horizontal = Horizontal
canvas-guide-position = Position ({ $unit })
canvas-guide-add = Add
canvas-guide-invalid = Not a length
canvas-guide-lock = Lock all
canvas-guide-clear = Delete all
canvas-measure-unit = Unit
canvas-measure-reading = dx { $dx } · dy { $dy } · length { $length } · angle { $angle }° ({ $unit })
canvas-measure-copy = Copy
canvas-measure-none = Drag on the sheet to measure

# The kinds of marks the mark tool offers (spec panels-domain 2.4.1).
mark-kind-crop = Crop marks
mark-kind-bleed = Bleed marks
mark-kind-fold = Fold marks
mark-kind-collating = Collating marks
mark-kind-registration = Registration marks
mark-kind-center = Centre marks
mark-kind-side_lay = Side lay marks
mark-kind-gripper = Gripper marks
mark-kind-color_bar = Colour bar
mark-kind-sheet_info = Sheet info line
mark-kind-text = Text
mark-kind-numbering = Numbering
mark-kind-barcode = Barcode / QR code
mark-kind-shape = Shape

# Dimensions over the sheet (spec canvas 7): what the field of a typed dimension is about.
canvas-dimension-gutter = Gutter
canvas-dimension-margin-left = Left margin
canvas-dimension-margin-right = Right margin
canvas-dimension-margin-bottom = Bottom margin
canvas-dimension-margin-top = Top margin
canvas-dimension-width = Width of the slot
canvas-dimension-height = Height of the slot
