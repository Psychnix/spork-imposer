# SPDX-License-Identifier: GPL-3.0-or-later
# Fehler in Ausdrücken, Platzhaltertexten und Bereichsausdrücken. Id: expr-<ErrorKind::code>.

expr-unexpected-char = Unerwartetes Zeichen „{ $char }“.
expr-bad-number = Die Zahl ist nicht richtig geschrieben.
expr-unknown-unit = Unbekannte Einheit „{ $unit }“. Möglich sind mm, cm, in, pt und px@dpi.
expr-unterminated-string = Dem Text fehlt das schließende Anführungszeichen.
expr-bad-escape = Unbekannte Zeichenfolge „\{ $char }“.
expr-unexpected-token = Unerwartet: { $token }.
expr-unexpected-end = Der Ausdruck endet zu früh.
expr-unclosed-placeholder = Dem Platzhalter fehlt die schließende Klammer.
expr-unbalanced-if = „{"{"}if{"}"}“ und „{"{"}end{"}"}“ passen nicht zusammen.
expr-unknown-variable = Unbekannte Variable „{ $name }“.
expr-unknown-function = Unbekannte Funktion „{ $name }“.
expr-wrong-argument-count = { $function } erwartet { $expected } Argumente.
expr-type-mismatch = Die Werte passen nicht zusammen ({ $detail }).
expr-division-by-zero = Division durch null.
expr-bad-format = Die Formatangabe „{ $spec }“ passt nicht zum Wert.
expr-page-out-of-range = Seite { $page } liegt außerhalb von 1 bis { $count }.
expr-bad-step = Die Schrittweite muss mindestens 1 sein.
