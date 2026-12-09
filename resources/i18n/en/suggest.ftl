# SPDX-License-Identifier: GPL-3.0-or-later
# Layout suggestions of auto-planning (spec engine-planung 8 and 9): reason
# (suggest-reason-<kind>), state (suggest-status-<state>), cost basis.
# $value is the suggestion's value, $other the best value of the other suggestions shown.

## Reason

suggest-reason-only = The only valid option
suggest-reason-paper = Fewer press sheets: { $value } instead of { $other }
suggest-reason-forms = Fewer forms: { $value } instead of { $other }
suggest-reason-plates = Fewer plates: { $value } instead of { $other }
suggest-reason-utilization = Better sheet utilisation: { $value }% instead of { $other }%
suggest-reason-blanks = Fewer blank pages: { $value } instead of { $other }
suggest-reason-folds = Fewer signatures to fold: { $value } instead of { $other }
suggest-reason-cuts = Fewer cuts: { $value } instead of { $other }
suggest-reason-overall = Best overall across all parts of the cost
suggest-reason-other-press = Alternative on another press
suggest-reason-other-sheet = Alternative on another sheet size
suggest-reason-other-scheme = Alternative with another fold scheme
suggest-reason-other-work-style = Alternative with another work style

## State

suggest-status-ok = Valid candidates: { $valid } of { $candidates }
suggest-status-unknown-part = The product part does not exist.
suggest-status-unsupported = Auto-planning makes no suggestions for this part: it is planned neither in signatures nor in step and repeat (e.g. spiral or wire-o binding).
suggest-status-none-valid = No candidate keeps the hard rules ({ $candidates } checked).

## Cost basis

suggest-basis-money = Cost
suggest-basis-points = Points (cost cannot be calculated)
