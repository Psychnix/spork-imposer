# Spec: Duplex-Passerkorrektur und Passer-Testbogen (5.15)

Stand: M5. Gilt für `spork_engine::output::press_output`, `spork_engine::registration` und die Anwendung in `spork-pdf`. Begriffe: Glossar (`docs/plan/12-risiken-glossar.md` 12.3) „Duplex-Passerkorrektur“, „Passer-Testbogen“, „Messpunkt“.

## 1. Zweck
Eine Duplex-Digitaldruckmaschine legt die Rückseite mit einem kleinen, wiederholbaren Fehler gegen die Vorderseite: verschoben, leicht gedreht, gestreckt oder geschert. Der Fehler hängt von Presse und Papier ab. Die Engine gleicht ihn aus, indem sie den Inhalt der Rückseite vor der Ausgabe umgekehrt verzerrt. Die Werte ermittelt der Bediener einmal mit einem Testbogen.

**Anforderung:** Der Bediener druckt den Passer-Testbogen duplex, liest an fünf Messpunkten zwei Werte ab und trägt sie ein. Die Engine berechnet daraus die Korrektur. Abnahme: Ein simulierter Passerfehler aus Versatz, Drehung, Maßstab und Scherung ergibt Ablesungen, aus denen die Engine eine Korrektur berechnet, die den Fehler bis auf 0,001 mm ausgleicht; mit einer schon wirksamen Korrektur gilt dasselbe für die neue Korrektur.

## 2. Die Korrektur (`DuplexOffset`)
- Werte: Versatz `dx` nach rechts und `dy` nach oben, Drehung `rotation` in Grad im Uhrzeigersinn, Maßstab `scale_x` und `scale_y` (beide > 0), Scherung `shear` (x wird um `shear` × y verschoben).
- Bezugssystem ist die Rückseite, wie sie an die Presse geht: die Ausgabeseite nach ihrer Drehung (`output::plan_output`, Plan 6.4), Ursprung unten links. So bleiben die Werte gleich, wie auch immer ein Auftrag den Bogen ausrichtet.
- Reihenfolge um die Mitte der Ausgabeseite: Maßstab, Scherung, Drehung, dann Versatz (`DuplexOffset::transform`).
- Wirkt nur auf den Inhalt der Rückseiten-Ausgabeseite, nicht auf ihre Boxen, und nur in der Ausgabe: Geometrie, Vorschau und JDF bleiben unverändert.

## 3. Wirksame Korrektur je Bogen (`output::press_output`)
- Die Presse eines Bogens ist die Presse im Bogen-Setup seines Layouts (`sheet.press`), aus der Bibliothek des Auftrags.
- Korrektur: `back_registration` des Bogen-Setups, sonst die der Presse, sonst keine.
- Wenden der Rückseite (`duplex_turn`): nur bei Pressen ohne Platten (Digital, Großformat), aus der Presse. Offsetpressen bekommen kein Wenden; eine dort eingetragene Korrektur gilt trotzdem.
- Ohne Layout gibt es weder Korrektur noch Wenden. Ohne Presse gilt nur die Korrektur des Bogen-Setups, ohne Wenden.
- Angewandt wird sie nur auf Bogen mit eigener Rückseitenform (Schön- und Widerdruck, Perfektor); Umschlagen und Umstülpen haben keine Rückseiten-Ausgabeseite.

## 4. Passer-Testbogen (`registration::test_sheet`)
- Eingaben: die Presse, das Bogenformat (Breite × Höhe, wie der Bogen in die Presse läuft), je ein Titel für Vorder- und Rückseite und das Textmaß, mit dem Zahlen und Buchstaben gesetzt werden. Die Titel kommen vom Aufrufer, damit sie in der Sprache der Oberfläche stehen; ein leerer Titel entfällt.
- Ergebnis: ein `ImposedJob` mit einem Bogen im Schön- und Widerdruck, ohne Platte, eine Kopie. Druckbarer Bereich: Bogen minus nicht druckbare Ränder der Presse. Alle Marken haben die Herkunft `MarkOrigin::RegistrationTest`, Farbe Schwarz (Prozessfarbe K 100 %), Linien 0,1 mm, Schrift Inter.
- **Messpunkte** A–E, von vorn gesehen: A oben links, B oben rechts, C unten rechts, D unten links, je 20 mm von den Kanten des druckbaren Bereichs eingerückt; E in seiner Mitte. Ist der druckbare Bereich in einer Richtung kleiner als 80 mm, gibt es keinen Testbogen (`TestSheetError::TooSmall`).
- **Vorderseite** je Messpunkt P:
  - X-Skala: Grundlinie von P + (−10 mm, 3 mm) bis P + (10 mm, 3 mm); Striche nach oben alle 0,5 mm, 1,5 mm lang, ganze Millimeter 2,5 mm, Vielfache von 5 mm 4 mm. Zahlen −10, −5, 0, 5, 10 (6 pt) mittig 1 mm über den langen Strichen.
  - Y-Skala: dieselbe Teilung senkrecht, Grundlinie von P + (3 mm, −10 mm) bis P + (3 mm, 10 mm), Striche nach rechts, Zahlen 1 mm rechts der langen Striche.
  - Der Buchstabe des Punkts (12 pt) unten links bei P + (−10 mm, −8 mm).
  - Titel (9 pt) unten links im druckbaren Bereich, 5 mm eingerückt.
- **Rückseite** (in Koordinaten der Rückseite, also von hinten gesehen; nach Spec Geometrie 4 x → Breite − x):
  - je Messpunkt eine senkrechte Messlinie, die von vorn gesehen bei x = P.x liegt und von P.y + 1 mm bis P.y + 9 mm reicht, also die X-Skala kreuzt;
  - eine waagerechte Messlinie bei y = P.y von P.x + 1 mm bis P.x + 9 mm, die die Y-Skala kreuzt;
  - der Buchstabe des Punkts (12 pt), lesbar von hinten, bei der gespiegelten Stelle;
  - Titel wie vorn, lesbar von hinten.
- Gedruckt wird der Testbogen wie jeder Bogen über `output::plan_output` mit der Presse; die dort wirksame Korrektur wird mitgedruckt.

## 5. Ablesen
Der Bediener hält den gedruckten Bogen von vorn gegen das Licht. Je Messpunkt liest er ab, wo die durchscheinende Messlinie der Rückseite die X-Skala und die Y-Skala schneidet, in Millimetern mit dem Vorzeichen der Skala (rechts und oben positiv). Liegt die Rückseite genau, liest er überall 0.

## 6. Berechnung (`registration::calibrate`)
- Eingaben: der Testbogen, die geplante Rückseiten-Ausgabeseite (`ComposePage` mit Drehung und der beim Druck wirksamen Korrektur) und die Ablesungen (je Messpunkt x und y, jede einzeln optional).
- Modell: K bildet Punkte der Vorderseite auf die Rückseiten-Ausgabeseite ab (Spiegeln zur Rückseite, dann die Abbildung der Komposition auf die Ausgabeseite: Verschieben zum Ursprung und Drehen der Seite). Die Presse druckt einen Punkt q der Ausgabeseite bei G(q), G affin. Von vorn gesehen ist der Versatz einer Messlinie am Ort L: d(L) = K⁻¹(G(K(L))) − L. Mit H = K⁻¹ ∘ G ∘ K gilt d(L) = (H − Id)(L), affin in den sechs Werten von H.
- Ort einer Ablesung: X bei (P.x, P.y + 5 mm), Y bei (P.x + 5 mm, P.y). Jede X-Ablesung ist die x-Komponente von d dort, jede Y-Ablesung die y-Komponente. Abgelesen wird eigentlich der Schnitt der verschobenen Linie mit der Skala; der Unterschied ist zweiter Ordnung (Versatz × Drehung, bei üblichen Fehlern unter 0,01 mm) und verschwindet beim Nachmessen mit der neuen Korrektur. Die Engine löst je Achse die drei Werte nach kleinsten Quadraten. Je Achse braucht sie drei Ablesungen an Orten, die nicht auf einer Linie liegen (`CalibrationError::TooFewReadings`).
- G enthält die beim Druck wirksame Korrektur C₀ (G = Fehler ∘ C₀). Die neue Korrektur ist C = C₀ ∘ G⁻¹; sie ersetzt C₀. Ohne C₀ gilt C₀ = Id.
- C wird in die Werte von Abschnitt 2 zerlegt: Der lineare Teil ist Drehung × (Scherung × Maßstab), also eine Drehung mal eine obere Dreiecksmatrix mit positiver Diagonale; der Versatz folgt aus der Mitte der Ausgabeseite. Ist der lineare Teil nicht umkehrbar oder spiegelt er, gibt es `CalibrationError::Degenerate`.
- Ergebnis: die neue Korrektur und die größte Abweichung einer Ablesung vom berechneten Modell (`residual`, mm). Die Oberfläche warnt ab 0,25 mm (`RESIDUAL_WARNING`): Dann ist wahrscheinlich eine Ablesung vertauscht oder falsch abgelesen. Beispiel: Mit allen zehn Ablesungen bleibt von 1 mm Fehler an einem Eckpunkt 0,3 mm als `residual`.

## 7. Tests
- Testbogen: Marken liegen im druckbaren Bereich; jede Messlinie der Rückseite liegt, zur Vorderseite gespiegelt, bei x = P.x bzw. y = P.y und kreuzt ihre Skala; zu kleiner Bogen gibt `TooSmall`.
- Berechnung: reiner Versatz von Hand nachgerechnet (Ablesung −1 mm in x ergibt `dx` = −1 mm bei gerader Ausgabe); simulierter Fehler mit allen sechs Werten, bei gerader und gedrehter Ausgabeseite und für beide Wendearten; mit schon wirksamer Korrektur; zu wenige oder kollineare Ablesungen; eine falsche Ablesung erhöht `residual`.
- Wirksame Korrektur: Bogen-Setup vor Presse, Offsetpresse ohne Wenden, Layout ohne Presse nur mit der Korrektur des Bogen-Setups, Bogen ohne Layout ohne beides.
