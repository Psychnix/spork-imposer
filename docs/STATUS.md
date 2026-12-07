# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M4 Engine I: Kern-Ausschießen (Block A, **Opus**), begonnen 2026-12-07.
- **Gerade:** Pipeline (5.1) mit allen Generatoren für M4, Bundzuwachs (5.11) und Anschnitt erzeugen (5.12) steht. Als Nächstes Markenauflösung (5.13).
- **Blockiert:** Der JDF-Falzkatalog als Testorakel (5.3 Punkt 6, 9.2 #4) braucht die JDF-Spezifikation von CIP4. Die Umgebung lässt `www.cip4.org` und `cip4.atlassian.net` jetzt zu, der Abruf wurde in der Sitzung aber nicht freigegeben. Lösung: die Spezifikation (PDF) ins Repo-Umfeld legen oder den Abruf erlauben.
- **M4 bisher:**
  - 2026-12-07 – **Anschnitt erzeugen (5.12):** Fehlt einer Seite mit „Anschnitt erzeugen“ an einer Kante Anschnitt, bekommt sie den Zielanschnitt. Beim Spiegeln und Strecken übernimmt die Komposition die Streifen. Beim Skalieren vergrößert die Engine die Seite minimal um die Endformatmitte. Nachbarregel und Obergrenze gelten weiter. `I_BLEED_GENERATED` je Seite.
  - 2026-12-07 – **Bundzuwachs (5.11):** Die Tiefe eines Blatts ergibt sich aus den Blattpaaren, die es am Bund umschließen. Beim Ineinanderstecken zählen sie über alle Lagen und über Layoutgrenzen eines Teils, beim Zusammentragen je Lage. Betrag aus der Papierdicke (linear oder π/2, mit Faktor) oder aus einer Tabelle. Verschieben zum Nullpunkt-Blatt (von außen oder innen gezählt) oder Skalieren zur Bundkante. Endformat und Clip bleiben stehen. Dazu `I_CREEP_APPLIED`, `creep_range` je Signatur und die Kalibrierhilfe `creep::calibrate`. Tests: 32 Seiten Rückstich auf 0,1 mm Papier ergeben je Seite genau Tiefe × 0,1 mm, auch über zwei Layouts verteilt.
  - 2026-12-07 – **Signaturen (5.3 Nr. 7, 5.4):** Generator für Falzbogen aus den Falzschemata des Auftrags. Zusammentragen und Ineinanderstecken. Lagen aus mehreren Bogen, gemeinsam gefalzt: Die Faltsimulation rechnet dafür mit n Papierlagen. Mehrere Falzbogen je Druckbogen, Kopf an Kopf oder Kopf an Fuß. Doppelnutzen mit doppelter Ergiebigkeit. Zellränder nach `StripCellParams` (Kopf, Fuß, Vorderkante, Bundsteg, Fräsrand, Vorfalz auf einer Hälfte). Falzlinien aus der Simulation mit Berg- und Talrichtung. Manueller Signaturplan mit gemischten Schemata, Leerseiten am Ende mit `I_BLANKS_ADDED`, Prüfung der Laufrichtung. Tests: Rückstich mit 8, 16, 32 und 64 Seiten (Seiten am Bund ergeben P + 1), Klebebindung mit F16 + F8 + F4, zwei gemeinsam gefalzte Bogen ergeben die ineinandergesteckte Achtseitenlage, 2 × F8 im Umschlagen. Kein Anschnitt-Hinweis mehr an der Bundkante. Signaturnummern zählen im Teil über Layoutgrenzen weiter. „Kommen und Gehen“ (1.x) meldet vorerst `E_INVALID_VALUE`. Die Wahl gemischter Schemata durch die Engine kommt mit dem Optimierer (C07, M5).
  - 2026-12-07 – **Schneiden & Stapeln (5.7):** Stapelreihenfolge zeilen-, spaltenweise oder als Schlange, Leerplätze am Ende oder verteilt, Stapelhöhe mit Blöcken, Duplex-Items, Kopien je Item und Reihenmodus. Test: 1.000 Items auf 12 Nutzen ergeben nach Schneiden und Stapeln die Folge 1–1.000. Die Faltsimulation löst absolute Falzpositionen jetzt über die Paneelbreiten auf (Codex-Befund in PR #4).
  - 2026-12-07 – **Pipeline (5.1):** `spork_engine::plan` prüft den Auftrag, löst die Seiten auf, verteilt sie auf die Layouts (Bereich, Format, Bogenzahl; 5.16), lässt den Generator Nutzenblock und Belegung bilden, setzt den Block auf den Bogen und berechnet die Rückseite aus der Vorderseite (Schön- und Widerdruck, Perfektor, Umschlagen, Umstülpen; 5.5). `ImposePlan::sheet(i)` rechnet Platzierungen, Nachbarregel, Schnittlinien und Seitenzahlen eines Bogens erst bei Bedarf. Generatoren: N-up fortlaufend mit Kopien, zyklisch gefülltem letzten Bogen, Duplex-Paaren und beiden Arten der Kopfbindung (5.8); Step & Repeat mit Auto-Fit, gemischter Drehung, Drehung je Zeile, Schrittweite, Zeilenhöhen und Belegungsmustern vorn und hinten (5.6); freie Montage. Festlegungen in `docs/specs/engine-geometrie.md`.
  - 2026-12-07 – **Faltsimulation (5.3):** `spork_engine::fold::simulate` legt die Zellen des offenen Bogens Falz für Falz übereinander (Spiegeln an der Falzlinie, Lagen umkehren, oben oder unten anlegen) und liest daraus Seitenzahl, Kopfrichtung, Bundkante und Blatt jeder Zelle für Vorder- und Rückseite. Bund links, rechts (Leserichtung von rechts) oder oben (Kopfbindung). Eigenschaftstests über zufällige Falzfolgen mit Halb- und Drittelfalzen: jede Seite genau einmal, Vorder- und Rückseite einer Zelle sind ein Blatt, beide Seiten eines Blatts stehen nach dem Umblättern richtig, Seiten am Bund ergeben bei Falzen in der Mitte P + 1.
  - 2026-12-07 – **Seitengeometrie (5.2):** `spork_engine::page` bestimmt den Seitenrahmen (Rotate, UserUnit, Drehung und Spiegelung der Seitenanpassung, Endformat aus Trim-, Crop-, Media-, Art- oder eigenem Rahmen mit Ersatzkette), den verfügbaren Anschnitt je Kante und die CTM in den Nutzen mit Skalierung, Anker und Versatz. Wirksamer Anschnitt = min(verfügbar, gewünscht, Obergrenze), negative Werte schneiden ins Endformat. Nachbarregel: zu schmale Stege werden in der Mitte geteilt. Meldungen `I_TRIMBOX_FALLBACK`, `W_SCALED`, `W_PAGE_SIZE_MISMATCH` (nur ohne Skalierung) und `W_BLEED_MISSING`. Tests: Endformat-Ecken landen in allen Drehungen auf den Nutzenecken (±1e-6 pt), auch mit `/Rotate` und `/UserUnit`.

## Erledigt
Einzelheiten zu M0 und M1: `docs/status-archive/2026-12-m0-m1.md`, zu M2: `docs/status-archive/2026-12-m2.md`, zu M3: `docs/status-archive/2026-12-m3.md`.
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
- Bedeutung von Ankern, Versätzen und Beschnittmarken festlegen (Engine, M4) und danach die Position der eingebauten Marken prüfen; Variablen der Infozeile gegen den Render-Kontext prüfen.
- Namen eingebauter Presets übersetzbar machen (heute Deutsch) – spätestens M13.
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
