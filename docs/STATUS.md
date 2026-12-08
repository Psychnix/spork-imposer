# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M5 Engine II: Optimierung & Spezialfälle (Block A, **Opus**), begonnen 2026-12-08. Danach Halt an Abnahmepunkt 2.
- **Gerade:** 5.14 Auto-Planung, danach 5.15 Passer, 5.17 VDP.
- **Blockiert:** Der JDF-Falzkatalog als Testorakel (M4, 5.3 Punkt 6, 9.2 #4) braucht die JDF-Spezifikation von CIP4. Die Umgebung lässt `www.cip4.org` und `cip4.atlassian.net` zu, der Abruf wurde in der Sitzung aber nicht freigegeben. Lösung: die Spezifikation (PDF) ins Repo-Umfeld legen oder den Abruf erlauben.
- **M5 bisher:**
  - 2026-12-08 – Begonnen. Bestandsaufnahme: Die Zuordnungsregeln aus 5.16 (Bereich, Format, Bogenzahl) gibt es seit M4; es fehlte Katalog B08.
  - 2026-12-08 – **Gemischte Endformate (B08, 5.16):** `sizes::size_groups` ordnet die Seiten eines Layouts nach Endformat (0,5 mm Toleranz). Ein Layout mit gleichen Nutzen und Seiten mehrerer Endformate meldet `I_MIXED_PAGE_SIZES` (Texte DE/EN). `sizes::split_by_size` teilt es in ein Layout je Endformat, mit Formatregel und passender Nutzengröße (Spec Geometrie 8).
  - 2026-12-08 – **Signaturplan „Auto“ (C07, 5.4):** Neben dem Schema des Layouts nennt der Plan weitere erlaubte Schemata. Die Engine wählt exakt (dynamische Programmierung) den Plan mit den kleinsten gewichteten Kosten aus Leerseiten, Formen, Lagen und kleinen Lagen. Schemata, die nicht auf den Bogen passen, fallen weg. Kleine Lagen stehen am Ende, in der Mitte oder am Anfang, beim Ineinanderstecken standardmäßig innen. Golden-Job `sig-auto-plan-52` (Spec Geometrie 7b, Glossar).
  - 2026-12-08 – **Vakat-Strategien (C07, 5.4):** Leerseiten stehen am Ende, vor der letzten Seite (U4 bleibt U4) oder auf genannten Seitenzahlen, übrige am Ende (Spec Geometrie 7b).
  - 2026-12-08 – **Umschlag und Rückenbreite (C10, 5.4):** Die Rückenbreite folgt aus Blattzahl (mit ergänzten Leerseiten) × Blattdicke + Zugabe oder ist fest; eine feste Breite, die nicht mehr passt, meldet `W_SPINE_WIDTH_CHANGED`. Ein Umschlag aus vier Einzelseiten bekommt im Signatur-Layout den Rücken als Bundsteg und zwei Rilllinien. Als Montagefläche bekommt er Rilllinien an Rücken und Klappen; eine abweichende Rückenbreite meldet `W_SPINE_WIDTH_MISMATCH` mit Differenz. Ausgabe `ImposedJob.spines`. Ändern Leerseiten die Breite, plant die Engine ein zweites Mal (Spec Geometrie 7g).
  - 2026-12-08 – **Guillotine-Schnittplan (5.20):** Je Form zerlegt die Engine den Bogen rekursiv: Randschnitte, Streifen an Lücken, dann jede Gruppe gewendet, bis jedes Stück allein ist. Stücke sind die Nutzen, bei Signaturen die ganzen Falzbogen; frei gedrehte Nutzen werden als umschließendes Rechteck herausgeschnitten. Jeder Schnitt trägt Nummer, Linie, Maß ab Sattel, Wendung und Abfall. Von beiden ersten Richtungen gewinnt der Plan mit weniger Wendungen, dann weniger Schnitten. Ausgabe `ImposedJob.cut_plans`, je Plan die Bogen der Form. Nicht zerlegbare Formen melden `W_NOT_GUILLOTINE_CUTTABLE`. Die Statistik zählt die Schnitte des Plans. Die Golden-Tests spielen jeden Plan mit einem unabhängigen Schnitt-Simulator nach (Spec Geometrie 9a).
  - 2026-12-08 – **Sammelformen (5.9):** Mehrere Produkte teilen sich einen festen Bogen, jedes mit Menge, Priorität und erlaubter Drehung, dazu Abstand, Formgrenze und Formkosten. Phase 1 sucht Belegungen mit vier Packern (MaxRects BSSF/BAF, Skyline, Guillotine) und zwei festen Reihenfolgen für Zielauflagen ⌈Menge ÷ k⌉. Phase 2 verteilt die Mengen mit einem eigenen Simplex (Bogen oder Abfall minimieren), rundet auf oder ab mit Auffüllen und Restbelegung und spart Formen durch Weglassen oder Zusammenlegen, solange die Kosten nicht steigen. Die Formgrenze erzwingt das, notfalls fällt der Eintrag mit der niedrigsten Priorität weg (`W_GANG_ITEM_LEFT_OUT`, auch für Einträge ohne passende Seiten, zu große und doppelte). Jede Belegung wird eine Form mit eigener Auflage; beim Umschlagen und Umstülpen plant die Engine mit halben Mengen, weil jeder Bogen die Belegung zweimal druckt. `ImposedJob.gang_plans` nennt je Eintrag Menge und Produziertes sowie die LP-Schranke. 30 Einträge in rund 50 ms (Budget 2 s), 2.896 Bogen bei einer Schranke von 2.814. Zwei Golden-Jobs, Belegungen mit `guillotine_only` bestehen den Schnitt-Simulator; 37 gezielte Mutationen werden alle erkannt (Spec Geometrie 7h, Glossar).
  - 2026-12-08 – **Kacheln (5.10):** Jede Seite wird ein Plakat und jede Kachel ein eigener Bogen. Die Zellen sind gleich groß (kleinste Anzahl, bei der jede Kachel mit Überlappung und Anschnitt passt) oder voll mit kleinerem Rest am Ende. Die Überlappung liegt mit Klebekante nur auf deren Seite, sonst an beiden inneren Kanten; Plakatkanten tragen den Anschnitt der Seite, innere Schnitte den größten vorhandenen. Aufrecht und gedreht werden verglichen, weniger Kacheln gewinnen. Optional Bezeichnung (Zeile als Buchstaben, Spalte als Zahl, Reihenfolge zeilen- oder spaltenweise, bei mehreren Plakaten mit Nummer) und Ausrichtungsmarken in der Überlappung (`MarkOrigin::Tiling`). Prozent-Skalierung der Seite gilt, Variablen `tile.*` für Markentexte. Zwei Golden-Jobs; 27 gezielte Mutationen werden alle erkannt (Spec Geometrie 7i, Spec Marken, Glossar).

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`, zu M2: `docs/status-archive/2026-12-m2.md`, zu M3: `docs/status-archive/2026-12-m3.md`, zu M4: `docs/status-archive/2026-12-m4.md`.
- 2026-12-05 – **M0:** Anforderungen und Masterplan, Aufteilung in `docs/plan/`, ADR 0001–0012; Review 1 (Fable) mit ADR 0014–0016, Kapitel 07b und Abschnitt 10.7.
- 2026-12-06 – **Oberfläche nativ in Rust** (ADR-0017). Unterstützte Systeme: Windows 10 22H2 und 11, macOS ab 13 (ADR-0005), Linux mit glibc ab 2.35, X11 oder Wayland.
- 2026-12-07 – **M1 abgeschlossen (Abnahmepunkt 1):** Native Abhängigkeiten ohne CMake (ADR-0018), PDF- und Render-Worker als Kindprozesse (ADR-0014, ADR-0019), CI auf drei Systemen, Toolkit egui mit DirectX 12 unter Windows (ADR-0013), Design-Prototyp mit den Vorschlägen U1–U11 (`docs/specs/ui-vorschlaege.md`). PR #1 gemergt.
- 2026-12-07 – **M2 abgeschlossen:** Geometrie, Ausdrücke, Datenmodell mit Schema und Migration, Bibliothek mit eingebauten Daten v1, Fluent-Texte DE/EN, Session mit Undo, Transaktionen und Sperrdatei. PR #2 nach 13 Review-Korrekturen gemergt.
- 2026-12-07 – **M3 abgeschlossen:** Quellanalyse, Bild-Eingang, Komposition mit Marken und Schriften, Ausgabe im PDF-Worker mit Rückfrage vor dem Ersetzen, PDF/X-Prüfung, QR-Orakel, Struktur- und Render-Vergleich. PR #3 nach mehreren Review-Runden gemergt.
- 2026-12-07 – **CachyOS in der CI** (Wunsch des Projektinhabers): Testjob `Test (cachyos)` im Container `cachyos/cachyos-v3`, seine Spike-PDFs gehen in den Byte-Vergleich ein (1.5, 9.5). Erster Lauf grün: GCC 16.2.1, 101 Tests, Spike-PDFs bytegleich mit den drei anderen Systemen. Ubuntu bleibt Referenz und Bausystem.
- 2026-12-08 – **M4 abgeschlossen** bis auf den JDF-Falzkatalog (blockiert, siehe oben): Pipeline, Seitengeometrie, Faltsimulation, Signaturen, Druckarten, Step & Repeat, Schneiden & Stapeln, N-up und Kopfbindung, Bundzuwachs, Anschnitt, Marken, Meldungen, Statistik, Falzprodukte, Doppelseiten, Determinismus; Abnahme mit Invarianten, 55 Golden-Jobs, QR-Orakel und Benchmarks; Durchstich-Viewer. PR #4 nach vielen Review-Runden gemergt.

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
