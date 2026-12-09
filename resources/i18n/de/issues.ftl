# SPDX-License-Identifier: GPL-3.0-or-later
# Prüfmeldungen (Plan 5.18). Id: issue-<Code in Kleinbuchstaben mit Bindestrichen>.
# Variablen kommen aus Issue.args; die englische Datei nutzt dieselben.

## Engine: Fehler

issue-e-sheet-too-small = Der Bogen ist zu klein für das Layout.
issue-e-slot-outside-sheet = Ein Nutzen liegt außerhalb des Bogens.
issue-e-slot-overlap = Zwei Nutzen überlappen sich.
issue-e-source-missing = Die Quelldatei fehlt.
issue-e-source-encrypted = Die Quelldatei ist verschlüsselt und kann nicht geöffnet werden.
issue-e-page-index-out-of-range = Seite { $page } gibt es nicht; die Quelle hat { $count } Seiten.

## Engine: Warnungen

issue-w-slot-outside-printable = Ein Nutzen ragt über den bedruckbaren Bereich hinaus.
issue-w-bleed-missing = Die Seite hat keinen Anschnitt.
issue-w-bleed-clipped-by-neighbor = Der Anschnitt wird vom Nachbarnutzen abgeschnitten.
issue-w-page-size-mismatch = Das Seitenformat passt nicht zum Nutzen.
issue-w-scaled = Die Seite wird skaliert.
issue-w-grain-direction = Die Laufrichtung des Papiers passt nicht zur Falzrichtung.
issue-w-mark-overlaps-content = Eine Marke überdeckt Seiteninhalt.
issue-w-mark-clipped = Eine Marke liegt teilweise außerhalb des Bogens.
issue-w-not-guillotine-cuttable = Die Anordnung lässt sich nicht mit durchgehenden Schnitten trennen.
issue-w-spine-width-changed = Die berechnete Rückenbreite ({ $computed } mm) weicht von der festen ({ $fixed } mm) um { $diff } mm ab. Seitenzahl oder Papier haben sich geändert.
issue-w-spine-width-mismatch = Die Rückenbreite des Umschlags ({ $actual } mm) passt nicht zum Inhalt ({ $expected } mm, Differenz { $diff } mm). Der Rücken lässt sich mittig ausgleichen.
issue-w-gang-item-left-out = { $product } fehlt in der Sammelform: { $cause ->
    [pages] Das Produkt hat keine Seiten oder mehr als zwei.
    [size] Es passt in keiner Lage auf den Bogen.
   *[forms] Unter der Formgrenze ist kein Platz mehr; Einträge mit niedriger Priorität fallen zuerst weg.
    [duplicate] Das Produkt steht schon in einem anderen Eintrag.
    [hidden] Alle seine Nutzen sind ausgeblendet; mehr Auflage hilft nicht.
}
issue-w-export-incomplete = { $format } enthält nicht alle Angaben: { $what ->
    [media] Es ist kein Papier angegeben.
    [device] Es ist keine Druckmaschine angegeben.
    [fold_catalog] Das Falzschema hat keine Nummer im Falzkatalog.
    [cut_plan] Für den Bogen gibt es keinen Schnittplan.
    [fold] Das Layout hat kein Falzschema.
   *[other] { $what }
}
issue-w-pdfx-not-labeled = Die Ausgabe wird nicht als { $standard } gekennzeichnet: { $reason ->
    [output_intent] Es gibt keine Ausgabebedingung.
    [intent_color] Die Ausgabebedingung hat den Farbraum { $color }; die Norm verlangt CMYK oder Grau.
    [encrypted] Die Quelldatei ist verschlüsselt.
    [version] Die Quelldatei hat PDF { $version }; die Norm erlaubt weniger.
    [intent_mismatch] Die Quelldatei ist für eine andere Ausgabebedingung angelegt.
    [font] Die Schrift { $font } ist nicht eingebettet.
    [color] Die Quelldatei nutzt den Farbraum { $color }, den die Norm hier nicht erlaubt.
    [transparency] Die Quelldatei enthält Transparenz.
    [page_size] Der Bogen ist länger als 5,08 m.
    [layers] Die Norm erlaubt keine Ebenen.
   *[other] { $reason }
}
issue-w-mixed-output-intents = Die Quelldatei ist für { $found } angelegt, die Ausgabe für { $expected }.
issue-w-low-res-image = Bilder auf Seite { $pages } haben nur { $ppi } ppi; gefordert sind { $min } ppi.
issue-w-rgb-content = Seite { $pages } enthält RGB-Inhalte.
issue-w-font-not-embedded = Die Schrift { $font } ist nicht eingebettet (Seite { $pages }).
issue-w-font-substituted = Die Schrift { $font } ist nicht verfügbar oder darf nicht eingebettet werden; Marken verwenden stattdessen { $used }.
issue-w-glyph-missing = Keine Schrift enthält die Zeichen „{ $chars }“ (Schrift { $font }); sie erscheinen als leere Kästchen.
issue-w-spot-name-conflict = Die Sonderfarbe { $color } ist unter gleichem Namen unterschiedlich definiert.
issue-w-transparency-for-pdfx1a = Seite { $pages } enthält Transparenz, PDF/X-1a erlaubt keine.

## Engine: Hinweise

issue-i-blanks-added = Vakatseiten wurden ergänzt.
issue-i-trimbox-fallback = Die Seite hat keine TrimBox; das Endformat stammt aus einem anderen Seitenrahmen.
issue-i-bleed-generated = Der Anschnitt wurde erzeugt.
issue-i-creep-applied = Der Bundzuwachs wird ausgeglichen.
issue-i-spreads-detected = { $count ->
    [one] Seite { $first } ist eine Doppelseite in Leseansicht. Mit „Doppelseiten teilen“ wird sie zu Einzelseiten.
   *[other] { $count } Seiten ab Seite { $first } sind Doppelseiten in Leseansicht. Mit „Doppelseiten teilen“ werden sie zu Einzelseiten.
}
issue-i-mixed-page-sizes = Die Seiten dieses Layouts haben { $count } Endformate ({ $sizes } mm). Mit „Nach Endformat aufteilen“ erhält jedes Endformat ein eigenes Layout.
issue-i-source-protected = Die Quelldatei ist verschlüsselt. Sie lässt sich ausschießen, die Ausgabe wird aber nicht als PDF/X gekennzeichnet.
issue-i-source-repaired = Die Quelldatei war beschädigt und wurde beim Lesen repariert ({ $count } Stellen).
issue-i-image-dpi-assumed = Das Bild nennt keine Auflösung. Seine Größe ergibt sich aus angenommenen { $dpi } dpi.

## Prüfung des Auftrags

issue-e-schema-version = Das Dateiformat hat Version { $found }, erwartet wird { $expected }.
issue-e-duplicate-id = Die Kennung { $id } kommt mehrfach vor.
issue-e-unknown-reference =
    { $kind ->
        [source] Die Quelle { $id } gibt es nicht.
        [page] Die Seite { $id } gibt es nicht.
        [part] Den Produktteil { $id } gibt es nicht.
        [product] Das Produkt { $id } gibt es nicht.
       *[other] Der Verweis auf { $id } führt ins Leere.
    }
issue-e-invalid-value = Der Wert { $value } ist hier nicht zulässig.
issue-e-invalid-expression = Der Ausdruck ist fehlerhaft.
issue-e-preset-missing = Das Preset { $id } fehlt im Auftrag und in der Bibliothek.
issue-w-preset-not-embedded = Das Preset { $id } ist nicht im Auftrag gespeichert; auf einem anderen Rechner kann das Ergebnis abweichen.
issue-i-preset-changed = Das Preset „{ $name }“ hat sich in der Bibliothek geändert.
issue-w-page-in-several-parts = Die Seite gehört zu mehreren Produktteilen.
issue-i-page-unused = Die Seite ist keinem Produktteil zugeordnet.
