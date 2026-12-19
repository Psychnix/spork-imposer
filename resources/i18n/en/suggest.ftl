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

## Cards of the suggestions panel

suggestion-none-valid-hint = Loosen the press, the paper or the work style to get candidates.
suggestion-card-name = Variant { $number }: { $title }; utilisation { $utilization } percent, { $forms } forms, cost index { $index }; { $reason }
suggestion-figure-utilization = Utilisation
suggestion-figure-forms = Forms
suggestion-figure-index = Cost index
suggestion-figure-sheets = Sheets
suggestion-figure-paper = Press sheets
suggestion-figure-area = Area
suggestion-figure-plates = Plates
suggestion-figure-impressions = Impressions
suggestion-figure-folded = Folded sheets
suggestion-figure-cuts = Cuts
suggestion-figure-blanks = Blank pages
suggestion-figure-cost = Cost
suggestion-plates-estimated = { $count } (estimated)
suggestion-cost-unknown = Cost cannot be calculated
suggestion-style-simplex = Single sided
suggestion-style-work-and-back = Sheetwise
suggestion-style-work-and-turn = Work and turn
suggestion-style-work-and-tumble = Work and tumble
suggestion-style-perfecting = Perfecting
suggestion-style-work-and-twist = Work and twist

## Card titles and inputs (panels-core.md 10.3)

suggestion-title-pages = { $count } pages
suggestion-title-ups = { $count } up
suggestion-inputs = Inputs
suggestion-inputs-expert = Expert
suggestion-input-part = Part
suggestion-input-presses = Presses
suggestion-input-paper = Paper
suggestion-input-paper-hint = Used when the part names no paper.
suggestion-input-no-paper = No paper
suggestion-input-sheets = Sheet formats
suggestion-input-work-styles = Work styles
suggestion-input-folds = Fold schemes
suggestion-input-all = all
suggestion-input-any = Allow all
suggestion-input-against-grain = Allow against the grain
suggestion-input-folder = Limit by folding machine
suggestion-folder-width = Largest sheet, width
suggestion-folder-height = Largest sheet, height
suggestion-folder-folds = Most folds
suggestion-input-weights = Weights
suggestion-weight-paper = Paper
suggestion-weight-plates = Plates
suggestion-weight-forms = Forms
suggestion-weight-impressions = Impressions
suggestion-weight-folds = Folding
suggestion-weight-cuts = Cutting
suggestion-input-prices = Prices
suggestion-price-paper-m2 = Paper per m²
suggestion-price-folded = Per folded sheet
suggestion-price-cut = Per cut
suggestion-price-lift = Sheets per lift
