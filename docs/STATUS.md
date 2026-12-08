# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M4 Engine I: Kern-Ausschießen (Block A, **Opus**), begonnen 2026-12-07.
- **Gerade:** M4 ist bis auf den JDF-Falzkatalog umgesetzt: Engine, Abnahme und Durchstich-Viewer sind fertig, PR #4 wartet auf die Durchsicht. Der Katalog folgt, sobald die Spezifikation vorliegt. Danach M5.
- **Blockiert:** Der JDF-Falzkatalog als Testorakel (5.3 Punkt 6, 9.2 #4) braucht die JDF-Spezifikation von CIP4. Die Umgebung lässt `www.cip4.org` und `cip4.atlassian.net` jetzt zu, der Abruf wurde in der Sitzung aber nicht freigegeben. Lösung: die Spezifikation (PDF) ins Repo-Umfeld legen oder den Abruf erlauben.
- **M4 bisher** (Einzelheiten: `docs/status-archive/2026-12-m4.md`):
  - 2026-12-08 – **Durchstich-Viewer:** `spork-app` öffnet eine PDF (Analyse im PDF-Worker) und bietet fünf Vorlagen: 2 × 2 fortlaufend, Rückstich mit Quartbogen, Klebebindung mit Oktavbogen, Schneiden & Stapeln 2 × 2 und Step & Repeat von Seite 1 auf SRA3. Er zeigt Vorder- und Rückseite jedes Bogens mit Seitenbildern aus dem Render-Worker, Schnitt- und Falzlinien und Pfadmarken, listet die Meldungen und exportiert eine PDF über den PDF-Worker. Die App liest keine fremde PDF selbst (ADR-0014). Texte stehen in `resources/i18n/*/app.ftl` (Deutsch und Englisch, `--lang`). `spork-app --check <pdf>` prüft den ganzen Weg ohne Fenster; mit der A5-Fixture laufen alle Vorlagen ohne Fehler. Schnitt- und Falzlinien und die Umrisse der Nutzen stehen wie die Marken an ihrer genauen Lage, nicht auf ganze Pixel gerundet. Kein Design, die Oberfläche kommt mit M7.
  - 2026-12-08 – **Review-Befunde Step & Repeat und Bundzuwachs (PR #4, drei):** Mit einer Matrix auf Vorder- und Rückseite zählen beide Seiten in derselben Seitengruppe; vorher ließen unterschiedlich große Einträge Seiten aus oder doppelten sie. Raster per Schrittweite nehmen Zeilenhöhen und Spaltenbreiten als Endformat ihrer Nutzen, beim Zählen und beim Setzen. Schneidet die Bogenbegrenzung eine Lage aus mehreren Bogen, umschließen spätere Layouts nur die Blattpaare der gedruckten Bogen.
  - 2026-12-08 – **Review-Befunde zur freien Drehung (PR #4, zwei):** Erzeugter Anschnitt (Spiegeln, Strecken) liegt bei einem frei gedrehten Nutzen an den gedrehten Kanten des Endformats, nicht am umschließenden Rechteck. Marken auf der Rückseite eines frei gedrehten Nutzens drehen wie seine Seite, auch beim Perfektor und Umstülpen.
  - 2026-12-08 – **Review-Befunde zum Viewer (PR #4, drei):** Exportieren geht erst, wenn das Ergebnis der aktuellen Quelle und Vorlage da ist; beim Wechsel der Quelle verschwinden die alten Nutzen sofort, und eine ältere Analyse ersetzt keine neuere. Ein laufender Export bleibt beim Wechsel der Quelle bestehen; Meldungen eines älteren Exports zählen nicht. Seitenbilder stehen auch bei `/Rotate`, `/UserUnit` und versetzter MediaBox richtig im Nutzen.
  - 2026-12-08 – **Review-Befunde (PR #4, weitere fünf):** Ein Nutzen ohne Breite oder Höhe meldet `E_INVALID_VALUE`, statt endlos zu zählen; ein Abstand, der einen ganzen Nutzen zurücknimmt, beendet die Zählung. Raster per Schrittweite drehen ihre Nutzen wie verlangt (fest, je Zeile oder automatisch). Manuell gesetzte Nutzen behalten ihre Schnittmarken an den gewählten Ecken, auf der Rückseite gespiegelt. Nutzen nur auf der Rückseite bekommen eine laufende Nummer. Ein freier Winkel auf einem gedrehten Nutzen stellt zuerst die Proportion der Seite wieder her.
  - 2026-12-08 – **Abnahme:** Invarianten 9.2 #1–#3 und #5–#7 als Property-Test; #4 prüft das QR-Orakel über Falzen und Lesen, der Vergleich mit dem JDF-Katalog fehlt noch. 55 Golden-Jobs, auf allen drei Systemen bytegleich. QR-Orakel grün für Rückstich 8/16/32/64 S., Klebebindung mit gemischten Falzbögen, Umschlagen/Umstülpen, Schneiden & Stapeln 1.000 und beide Arten der Kopfbindung. Benchmarks: Buch mit 1.024 Seiten 9,4 ms (Budget 50 ms), Neuberechnung eines Layouts 4,9 ms (Budget 10 ms).
  - 2026-12-07/08 – **Engine 5.1–5.8, 5.11–5.13, 5.18–5.19, 5.21–5.23:** Pipeline, Seitengeometrie, Faltsimulation, Signaturen, Druckarten, Step & Repeat, Schneiden & Stapeln, N-up und Kopfbindung, Bundzuwachs, Anschnitt, Marken mit Barcodes, Farbkontrollstreifen und Schneidesystem-Profilen, Meldungen, Statistik, gefalzte Produkte, Doppelseiten, Determinismus; dazu die Review-Befunde aus PR #4. Festlegungen in den Specs Geometrie und Marken.

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`, zu M2: `docs/status-archive/2026-12-m2.md`, zu M3: `docs/status-archive/2026-12-m3.md`, zu M4: `docs/status-archive/2026-12-m4.md`.
- 2026-12-05 – **M0:** Anforderungen und Masterplan, Aufteilung in `docs/plan/`, ADR 0001–0012; Review 1 (Fable) mit ADR 0014–0016, Kapitel 07b und Abschnitt 10.7.
- 2026-12-06 – **Oberfläche nativ in Rust** (ADR-0017). Unterstützte Systeme: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux mit glibc ab 2.35, X11 oder Wayland.
- 2026-12-07 – **M1 abgeschlossen (Abnahmepunkt 1):**
  - qpdf, zlib, libjpeg und libzint bauen ohne CMake auf allen drei Systemen (ADR-0018); die Spike-PDF mit Anschnitt und QR ist überall bytegleich.
  - PDF- und Render-Worker laufen als Kindprozesse (ADR-0014, ADR-0019); PDFium chromium/8179; Fixtures mit 1.024 Seiten; CI auf drei Systemen, mit Cache unter 8 min.
  - Toolkit egui (ADR-0013); das erste Vorschaubild in unter 300 ms ist Aufgabe für M7.
  - DirectX 12 gegen Vulkan gemessen (Projektinhaber, Windows 10, GTX 1060): bei warmem Start gleich schnell, erstes Vorschaubild nach 417–422 ms. Unter Windows wird DirectX 12 fest eingestellt (robuster, wie in der CI). Engpässe für M7: Fensteraufbau rund 400 ms, Render-Worker rund 350 ms (ADR-0013).
  - Design-Prototyp gebaut; die Gestaltungsvorschläge des Projektinhabers gelten als Rückmeldung und stehen als U1–U11 in `docs/specs/ui-vorschlaege.md` (Neutrales Pult, zehn Akzentfarben, Ausweichpaare für Statusfarben). Standard-Akzentfarbe Hellblau (Dunkel) und Dunkelblau (Hell) bestätigt.
  - PR #1 gemergt; Ruleset für `main` aktiv.
- 2026-12-07 – **M2 abgeschlossen:** Geometrie, Ausdrücke, Datenmodell mit Schema und Migration, Bibliothek mit eingebauten Daten v1, Fluent-Texte DE/EN, Session mit Undo, Transaktionen und Sperrdatei. PR #2 nach 13 Review-Korrekturen gemergt.
- 2026-12-07 – **M3 abgeschlossen:** Quellanalyse, Bild-Eingang, Komposition mit Marken und Schriften, Ausgabe im PDF-Worker mit Rückfrage vor dem Ersetzen, PDF/X-Prüfung, QR-Orakel, Struktur- und Render-Vergleich. PR #3 nach mehreren Review-Runden gemergt.
- 2026-12-07 – **CachyOS in der CI** (Wunsch des Projektinhabers): Testjob `Test (cachyos)` im Container `cachyos/cachyos-v3`, seine Spike-PDFs gehen in den Byte-Vergleich ein (1.5, 9.5). Erster Lauf grün: GCC 16.2.1, 101 Tests, Spike-PDFs bytegleich mit den drei anderen Systemen. Ubuntu bleibt Referenz und Bausystem.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017), Toolkit egui (ADR-0013); M1 wuchs dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).
- `SECURITY.md` aus M13 (Kap. 11) vorgezogen, weil das Repo schon öffentlich ist.
- Linux-AppImage des Testpakets aus `release.yml` (M13) vorgezogen: Jeder CI-Lauf baut es im Job „spike“ (Wunsch des Projektinhabers, damit Linux-Tester schneller testen; 9.5). Dafür gibt es den neuen Ordner `packaging/linux/`, den 3.2 noch nicht vorsieht.
- macOS ab 13 statt ab 11 (1.5), weil die vorgebauten PDFium-Binaries macOS 13 verlangen (ADR-0005, Entscheidung des Projektinhabers).
- Textformung mit `harfrust` statt `rustybuzz`, weil `rustybuzz` nicht mehr gepflegt wird (RUSTSEC-2026-0206; 6.4 Punkt 5, ADR-0020).
- Toolkit-Spike in `spikes/` (je Kandidat ein Crate plus gemeinsamer Kern) statt je einer Crate `spork-app` pro Kandidat: So bleibt `app/` frei für die gewählte App, und beide Kandidaten nutzen dieselbe Logik und Messung.

## Offene Punkte

Später:
- Maße und Lage der mitgelieferten Schneidesystem-Profile (`resources/library/marks/markset.cutter.*.json`, Spec Marken 7.14) an den Herstellerunterlagen prüfen. Heute sind es Startwerte aus öffentlichen Angaben – vor Version 1.0.
- Namen eingebauter Presets übersetzbar machen (heute Deutsch) – spätestens M13.
- `E_SOURCE_ENCRYPTED` meldet noch niemand: Die Analyse liefert für eine verschlüsselte Quelle ohne passendes Passwort den Fehler `Password`, die Meldung setzt der Aufrufer – mit den CLI-Befehlen (M6a) und dem Hotfolder (8.x).
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Performance-Budgets (9.4): Die CI prüft heute die Budgets selbst. Das Scheitern bei mehr als 20 % Regression braucht gespeicherte Vergleichswerte je Runner-Typ – mit den App-Budgets (Kaltstart, Bildrate) in M7/M8.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
