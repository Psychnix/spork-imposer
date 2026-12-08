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
session-error-locked = The job is open elsewhere.
session-error-io = The file cannot be read or written.
