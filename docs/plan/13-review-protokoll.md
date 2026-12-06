# 13 – Review-Protokoll

> Was Reviews am Plan gefunden und geändert haben. Jede Zeile nennt die Stelle, an der es jetzt steht. Neue Reviews hängen unten an.

## Review 1 – Gesamtplan, 2026-12-05 (Fable, auf Wunsch des Projektinhabers)

### A. Fehler im Plan (wären zu Fehlern im Produkt geworden)
| # | Befund | Korrektur |
|---|---|---|
| A1 | **Anschnitt wäre abgeschnitten worden.** qpdf setzt den Rahmen einer eingebetteten Seite auf die TrimBox. Nachgemessen mit qpdf 12.4. | 6.4 Punkt 2: Rahmen wird auf die MediaBox gesetzt, Pflichttest; Invariante 9.2 Nr. 10 |
| A2 | Perfektor war wie Schön- und Widerdruck beschrieben. Die Maschine wendet aber um die horizontale Achse. | 5.5 |
| A3 | Der Kalender kannte nur das Umklappen. Es fehlte das Wenden: Die Rückseite von Blatt i trägt Seite N+1−i. | 5.8: Kopfbindung mit Umklappen und Wenden; 4.3 |
| A4 | Für Schneid- und Rillautomaten fehlte eine Belegung, die Bogen für Bogen fortlaufend ist. | 5.7 Reihenmodus, 4.4 |
| A5 | Teile verwiesen über Seitenbereiche auf die Seitenliste. Das bricht bei jedem Einfügen oder Löschen. | 4.3: Teile besitzen ID-Listen |
| A6 | `Tab` als Fokusmodus hätte die Tastaturnavigation blockiert. | 7.3, 7.7: `Umschalt+Leertaste`; Tastenkürzel frei belegbar (7.1 Nr. 12) |
| A7 | ADR-012 („keine Netzwerkzugriffe“) widersprach den Webhooks im Hotfolder. | ADR-012, 8.3 |
| A8 | „PDF/X-4-Ausgabe“ versprach Konformität, die wir ohne Konvertierung nicht garantieren können. | 6.4 Punkt 1: Kennung nur nach Voraussetzungsprüfung |
| A9 | Die Vorschau galt stillschweigend als farbrichtig. PDFium rechnet CMYK nur genähert und simuliert kein Überdrucken. | 6.3, 7.1 Nr. 17, R16 |

### B. Lücken im Fachlichen
| # | Lücke | Jetzt in |
|---|---|---|
| B1 | Doppelseiten (Leseansicht) als Eingang teilen | 5.22, B06 |
| B2 | Umschlag als eine Montagefläche mit Rücken; Prüfung der Rückenbreite; Klappen | 4.3, 5.4, C10 |
| B3 | Flyer (Wickel-, Zickzack-, Altarfalz) als eigenes Produkt mit Falz- und Rillmarken | 5.21, C12 |
| B4 | Lagen: mehrere Bogen, gesammelt und als Stapel gefalzt | 4.4, 5.4, C03 |
| B5 | Doppelnutzen; Kommen und Gehen (1.x) | 4.4, 5.3, C04 |
| B6 | Ergiebigkeit, Zuschuss, Druckauflage; Klickpreis; Plattenzahl als Schätzung oder exakt | 5.5, 5.14, D09 |
| B7 | Mehrere Produkte in einem Auftrag (Grundlage der Sammelform, passt zu JDF) | 4.3, C22 |
| B8 | Duplex-Wendeart der Presse | 4.7, 5.5, D07 |
| B9 | Etikettenraster per Rand + Schrittweite | 5.6, C17 |
| B10 | Schrift: Shaping, Ersatzschriften, Systemschriften, Einbettungsrechte | 6.4 Punkt 5, F13 |
| B11 | Bögen über 5,08 m | 6.4 Punkt 9, I07 |
| B12 | Vorlagen: Parameter-Bindung und Eingangszuordnung (welche Seite in welchen Teil) – ohne das funktionieren Hotfolder mit Umschlag + Inhalt nicht | 4.7, 8.3, J03 |
| B13 | Vorlagen mit automatischer Planung im Hotfolder | 8.3, J09 |

### C. Lücken in Architektur und Betrieb
| # | Lücke | Jetzt in |
|---|---|---|
| C1 | Kunden-PDFs wurden im Hauptprozess geparst. Ein Absturz hätte App oder Dienst mitgerissen. | ADR-014, 3.3, 6.5 |
| C2 | Bei 100.000 Datensätzen hätte das Ergebnis komplett im Speicher gelegen. | 4.8, 5.1: Berechnung je Bogen bei Bedarf |
| C3 | Der ganze Auftrag wäre bei jeder Änderung an die Oberfläche geschickt worden. | 3.4: Ausschnitte |
| C4 | „Bitidentisch“ war nicht abgesichert: Zufalls-IDs, Zeitstempel, Trigonometrie je Plattform. | ADR-016, 4.1, 5.23 |
| C5 | Zweites Fenster war als gegeben angenommen. In Tauri ist es unbelegt. | 3.3, 4.9, M1-Spike, ADR-013, R15 |
| C6 | Hotfolder: kein Wiederanlauf nach Absturz, keine Lösung für Netzlaufwerke, kein Besitzer-Lock | 8.3 |
| C7 | Quelldateien wären unter Windows gesperrt geblieben. | 6.3, 9.1 |
| C8 | Datenschutz bei variablen Daten (Cache, Protokolle, Ablage) | 3.6, 8.3, R21 |
| C9 | Dezimalkomma, Dateizuordnung, Einzelinstanz, Lineal-Ursprung, Passwörter, Lock-Datei | 4.1, 3.6, 7.5, 4.9 |
| C10 | Transport der Session an Tauri gebunden; der Electron-Rückfall wäre teuer geworden. | ADR-015 |

### D. Lücken im Vorgehen
| # | Lücke | Jetzt in |
|---|---|---|
| D1 | **Die Oberfläche war nur Text.** Niemand hätte sie vor sieben Meilensteinen Umsetzung gesehen. | 7.12 Design-Prototyp in M1, Abnahmepunkte 1 und 3 |
| D2 | Kein Haltepunkt, an dem der Projektinhaber etwas prüft; kein Release vor 1.0 | 10.7 |
| D3 | Das Entscheidungstor in M1 hatte keine Kriterien. | M1: fünf Kriterien mit Folgen |
| D4 | Der schwierigste UI-Teil (Canvas-Mathematik) lag ganz bei Sonnet. | M6b: Canvas-Kern von Opus |
| D5 | Die Cloud-Umgebung der Sitzungen war nicht eingeplant (Setup-Skript, Freigaben; Windows und macOS nicht direkt testbar). | M1, R19 |
| D6 | CI-Kosten bei privatem Repo | 9.5, R18, offener Punkt 6 |
| D7 | Tests liefen nur in Chromium, die App aber auf zwei Systemen in WebKit. | 9.1 |
| D8 | macOS-Tests galten als nicht automatisierbar. Laut Tauri-Doku gibt es einen Weg. | 9.1, M1-Spike |
| D9 | Nicht-Ziele fehlten. | 0.2a |

### E. Nachgeprüfte Annahmen
| Annahme | Ergebnis | Quelle |
|---|---|---|
| qpdf-Rahmen einer eingebetteten Seite | TrimBox, nicht MediaBox | eigener Test (pikepdf 10.18 / qpdf 12.4), qpdf-Quelltext |
| Fertige Rust-Crate `qpdf` reicht | Nein, sie kennt das Einbetten von Seiten nicht; eigener Shim nötig | Crate-Quelltext |
| `window.open` in Tauri | Handler seit 2.8 vorhanden; Skriptbarkeit des neuen Fensters unbelegt | Tauri-Doku, dockview-Quelltext |
| Schnellster Weg für Bilddaten in Tauri | Keine belastbaren Zahlen; Windows-IPC gilt als langsam | Tauri-Doku und -Diskussionen |
| `tauri-specta` stabil | Nein, Release Candidate (rc.29, November 2026) | crates.io |
| PDFium farbverbindlich | Nein, feste CMYK-Näherung; Überdrucken wohl nicht simuliert | PDFium-Quelltext |
| macOS-Tests automatisierbar | Ja, über WebdriverIO mit eingebettetem Plugin (noch zu erproben) | Tauri-Doku |
| CI-Freikontingent privat | 12 USD im Monat, etwa 190 macOS-Minuten; öffentliche Repos kostenlos | GitHub-Doku |
| SignPath | OSI-Lizenz, bereits veröffentlicht, automatischer Build | signpath.org |

### F. Bewusst nicht geändert
- **Tauri bleibt erste Wahl.** Die Risiken (Linux-WebKit, zweites Fenster) sind real, aber das Tor in M1 hat jetzt feste Kriterien, und der Wechsel auf Electron ist durch ADR-015 billig.
- **Drei Modellwechsel** bleiben. M6 ist nur in M6a und M6b geteilt, beide Opus.
- **Umfang 1.0** ist gewachsen: 21 neue Katalogzeilen, davon 16 für 1.0. Das meiste davon ist klein. Größere Posten sind die Produkt-Ebene, die Prozessisolation, der Prototyp und der Canvas-Kern.
