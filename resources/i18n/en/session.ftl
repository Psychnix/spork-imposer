# SPDX-License-Identifier: GPL-3.0-or-later
# History entries (Label.key) and session errors (session-error-<code>).

## History

history-open = Opened
history-set-property = Set { $field } to { $value }
history-add-source = Added source { $name }
history-remove-source = Removed source
history-add-pages =
    { $count ->
        [one] Added 1 page
       *[other] Added { $count } pages
    }
history-remove-pages =
    { $count ->
        [one] Removed 1 page
       *[other] Removed { $count } pages
    }
history-split-spreads =
    { $count ->
        [one] Split 1 spread
       *[other] Split { $count } spreads
    }
history-set-part-pages = Changed page order
history-add-product = Added product { $name }
history-remove-product = Removed product
history-add-part = Added product part { $name }
history-remove-part = Removed product part
history-add-layout = Added layout { $name }
history-remove-layout = Removed layout
history-move-layout = Moved layout
history-add-mark = Added mark
history-remove-mark = Removed mark
history-set-slot-override = Changed slot by hand
history-clear-slot-override = Removed manual slot change
history-replace-job = Replaced job
history-move-pages =
    { $count ->
        [one] Moved 1 page
       *[other] Moved { $count } pages
    }
history-duplicate-layout = Duplicated layout
history-clear-overrides = Reset overrides
history-apply-suggestion = Applied suggestion
history-quickstart = Quick start: { $name }
history-apply-template = Applied template
history-apply-asset = Applied { $name }
history-add-sources =
    { $count ->
        [one] Added 1 source
       *[other] Added { $count } sources
    }
history-replace-source = Replaced source
history-check-sources = Checked links
history-relink-sources =
    { $count ->
        [one] 1 source relinked
       *[other] { $count } sources relinked
    }
history-source-pages = Pages adapted to the new source

## Canvas gestures (spec canvas 8.2)

history-move-slots = Moved slots
history-align-slots = Slots aligned
history-transform-slot = Transformed slot
history-drag-gutter = Changed gutter
history-move-block = Moved block
history-move-mark = Moved mark
history-guide = Changed guides
history-duplicate-items = Duplicated slots
history-grid-size = Changed grid
history-assign-pages =
    { $count ->
        [one] Assigned 1 page
       *[other] Assigned { $count } pages
    }
history-swap-slots = Swapped slots
history-split-by-size = Layout split by size

## Panels for marks, folding and output (M10)

history-edit-mark = Changed mark { $name }
history-reorder-marks = Reordered marks
history-add-marks =
    { $count ->
        [one] Added 1 mark
       *[other] Added { $count } marks
    }
history-detach-mark = Detached mark { $name } from its set
history-link-mark = Linked mark { $name } to its set
history-unpack-mark-set = Unpacked mark set { $name }
history-remove-mark-set = Removed mark set { $name }
history-edit-fold-scheme = Changed fold scheme { $name }
history-edit-signature-plan = Changed signature plan
history-edit-creep = Changed creep
history-edit-gang-items = Changed gang items
history-add-gang-product = Added gang product { $name }
history-apply-output-profile = Applied output profile { $name }
history-apply-registration = Applied registration correction

## Errors

session-error-no-such-document = The document is not open.
session-error-command-failed = The change is not possible.
session-error-tx-open = An edit is still in progress.
session-error-no-tx = No edit is in progress.
session-error-no-last-step = There is no last step that could be changed.
session-error-read-only = The job is open read-only.
session-error-no-path = The job has not been saved yet.
session-error-changed-on-disk = The file was changed by another program.
session-error-unsaved = The job has unsaved changes.
session-error-load-failed = The file cannot be loaded.
session-error-pack-invalid = The package is damaged or not allowed.
session-error-source-missing = Files for the package are missing.
session-error-locked = The job is open elsewhere.
session-error-io = The file cannot be read or written.
session-error-stale = The job has changed in the meantime. Please repeat the input on the new state.
session-error-no-such-sheet = This sheet no longer exists.
session-error-no-analysis = This source has not been analysed yet.
session-error-assign-impossible = Pages cannot be assigned or swapped here.
session-error-nothing-to-split = The pages of this layout have a single size.
session-error-no-secret-store = There is no key store for passwords.
session-error-secret-store = The key store refused the password.
session-error-busy = An export of this job is already running.
session-error-no-such-task = This task is no longer running.
session-error-worker-crashed = A helper process crashed. Please try again.
session-error-not-recorded = This request is not part of the recording.
session-error-no-such-asset = The library has no such entry.
session-error-name-taken = Another library entry already uses this file name.
session-error-no-workers = The helper processes for PDF files are not available.
session-error-no-data = The job has no open data source.
session-error-template-failed = The template cannot be applied with these values.
session-error-task-failed = The task failed.
session-error-password-required = The file is protected by a password.
session-error-no-press = The layout has no press.
session-error-no-sheet = The layout has no sheet.
session-error-test-sheet-too-small = The sheet is too small for the registration test sheet.
session-error-too-few-readings = The readings do not give a valid correction.
session-error-degenerate = The readings do not give a valid correction.
task-step-analyze = Checking files
task-step-suggest = Computing suggestions
task-step-export = Writing files
task-step-read-data = Reading data
task-step-pack = Writing the package
history-duplicate-pages = Duplicated pages
history-reverse-pages = Reversed page order
history-assign-part = Assigned pages to a part

## Command line (spork)

cli-auto-layout-none = The automatic planning finds no valid suggestion for part “{ $part }”.
cli-pages-needs-template = --pages only goes together with --template.
cli-pages-form = --pages { $value }: expected <file>=<page range>.
cli-pages-unknown-file = --pages: “{ $file }” is none of the input files.
cli-pages-range = --pages { $value }: { $error }
cli-pages-twice = --pages names “{ $file }” more than once.
cli-pages-empty = --pages { $value }: the range selects no page of “{ $file }”.
