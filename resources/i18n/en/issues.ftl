# SPDX-License-Identifier: GPL-3.0-or-later
# Findings (plan 5.18). Id: issue-<code in lowercase with dashes>.
# Variables come from Issue.args; the German file uses the same ones.

## Engine: errors

issue-e-sheet-too-small = The sheet is too small for the layout.
issue-e-slot-outside-sheet = A slot lies outside the sheet.
issue-e-slot-overlap = Two slots overlap.
issue-e-source-missing = The source file is missing.
issue-e-source-encrypted = The source file is encrypted and cannot be opened.
issue-e-page-index-out-of-range = There is no page { $page }; the source has { $count } pages.

## Engine: warnings

issue-w-slot-outside-printable = A slot extends beyond the printable area.
issue-w-bleed-missing = The page has no bleed.
issue-w-bleed-clipped-by-neighbor = The bleed is cut off by the neighbouring slot.
issue-w-page-size-mismatch = The page size does not match the slot.
issue-w-scaled = The page is scaled.
issue-w-grain-direction = The grain direction of the paper does not match the fold.
issue-w-mark-overlaps-content = A mark covers page content.
issue-w-mark-clipped = A mark lies partly outside the sheet.
issue-w-not-guillotine-cuttable = The arrangement cannot be separated with straight through cuts.
issue-w-spine-width-changed = The computed spine width ({ $computed } mm) differs from the fixed one ({ $fixed } mm) by { $diff } mm. The page count or the paper has changed.
issue-w-spine-width-mismatch = The spine width of the cover ({ $actual } mm) does not match the body ({ $expected } mm, difference { $diff } mm). The spine can be balanced to the centre.
issue-w-gang-item-left-out = { $product } is missing from the gang run: { $cause ->
    [pages] The product has no pages or more than two.
    [size] It fits on the sheet in neither orientation.
   *[forms] There is no room left within the form limit; items of lower priority go first.
    [duplicate] The product is already in another item.
    [hidden] All of its slots are hidden; a longer run does not help.
}
issue-w-export-incomplete = { $format } lacks some data: { $what ->
    [media] No paper is set.
    [device] No press is set.
    [fold_catalog] The fold scheme has no fold catalog number.
    [cut_plan] The sheet has no cut plan.
    [fold] The layout has no fold scheme.
   *[other] { $what }
}
issue-w-pdfx-not-labeled = The output is not labelled { $standard }: { $reason ->
    [output_intent] There is no output intent.
    [intent_color] The output intent has the colour space { $color }; the standard requires CMYK or grey.
    [encrypted] The source file is encrypted.
    [version] The source file is PDF { $version }; the standard allows less.
    [intent_mismatch] The source file was made for another printing condition.
    [font] The font { $font } is not embedded.
    [color] The source file uses the colour space { $color }, which the standard does not allow here.
    [transparency] The source file contains transparency.
    [page_size] The sheet is longer than 5.08 m.
    [layers] The standard allows no layers.
   *[other] { $reason }
}
issue-w-mixed-output-intents = The source file was made for { $found }, the output for { $expected }.
issue-w-low-res-image = Images on page { $pages } have only { $ppi } ppi; { $min } ppi are required.
issue-w-rgb-content = Page { $pages } contains RGB content.
issue-w-font-not-embedded = The font { $font } is not embedded (page { $pages }).
issue-w-font-substituted = The font { $font } is not available or may not be embedded; marks use { $used } instead.
issue-w-glyph-missing = No font has the characters “{ $chars }” (font { $font }); they appear as empty boxes.
issue-w-spot-name-conflict = The spot colour { $color } is defined differently under the same name.
issue-w-transparency-for-pdfx1a = Page { $pages } contains transparency, which PDF/X-1a does not allow.

## Engine: information

issue-i-blanks-added = Blank pages were added.
issue-i-trimbox-fallback = The page has no TrimBox; the trim size comes from another page box.
issue-i-bleed-generated = The bleed was generated.
issue-i-creep-applied = Creep is compensated.
issue-i-spreads-detected = { $count ->
    [one] Page { $first } is a reader spread. “Split spreads” turns it into single pages.
   *[other] { $count } pages from page { $first } are reader spreads. “Split spreads” turns them into single pages.
}
issue-i-mixed-page-sizes = The pages of this layout have { $count } trim sizes ({ $sizes } mm). “Split by trim size” gives each trim size a layout of its own.
issue-i-source-protected = The source file is encrypted. It can be imposed, but the output is not labelled as PDF/X.
issue-i-source-repaired = The source file was damaged and was repaired while reading ({ $count } places).
issue-i-image-dpi-assumed = The image states no resolution. Its size follows from an assumed { $dpi } dpi.

## Job validation

issue-e-schema-version = The file format has version { $found }, expected is { $expected }.
issue-e-duplicate-id = The id { $id } occurs more than once.
issue-e-unknown-reference =
    { $kind ->
        [source] There is no source { $id }.
        [page] There is no page { $id }.
        [part] There is no product part { $id }.
        [product] There is no product { $id }.
       *[other] The reference to { $id } leads nowhere.
    }
issue-e-invalid-value = The value { $value } is not allowed here.
issue-e-invalid-expression = The expression is invalid.
issue-e-preset-missing = The preset { $id } is missing from the job and the library.
issue-w-preset-not-embedded = The preset { $id } is not saved in the job; the result may differ on another computer.
issue-i-preset-changed = The preset “{ $name }” has changed in the library.
issue-w-page-in-several-parts = The page belongs to more than one product part.
issue-i-page-unused = The page is not assigned to any product part.
