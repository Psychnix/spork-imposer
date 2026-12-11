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
