# 02 – Feature-Katalog (verbindlich)

> **Release:** Version, in der die Funktion vollständig (Engine + UI + CLI) verfügbar ist. **M:** Meilenstein Engine/UI. Diese Tabelle ist die Funktions-Checkliste für M10 und M14. Änderungen nur per ADR.

## A – Eingabe & Quellen
| ID | Funktion | Release | M |
|---|---|---|---|
| A01 | PDF-Import inkl. defekter (Reparatur) & verschlüsselter Dateien | 1.0 | M3/M9 |
| A02 | Rasterbilder JPEG, PNG, TIFF (inkl. CMYK und 16 bit) | 1.0 | M3 |
| A03 | Weitere Rasterformate (u. a. GIF, BMP, WebP, TGA, PSD, PCX, PICT) | 1.x | – |
| A04 | PostScript/EPS (via Ghostscript) | 2.x | – |
| A05 | Drag & Drop, Mehrfachimport; Import-Ziel: an den aktiven Teil anhängen, vor der ausgewählten Seite einfügen, als neuen Teil anlegen, vorhandene Seiten ersetzen | 1.0 | M9 |
| A06 | Verknüpfungsprüfung, Neu verknüpfen, Quelle ersetzen (Layout und Seitenzuordnung bleiben erhalten) | 1.0 | M11 |
| A07 | Dateiüberwachung mit Hinweis/Auto-Neuladen | 1.0 | M11 |
| A08 | Quellanalyse (Boxen, Farben, Sonderfarben, Schriften, Bild-ppi, PDF/X, Transparenz) | 1.0 | M3 |
| A09 | Paket `.sporkpack` (Job + Quellen + Presets) | 1.0 | M11 |

## B – Seiten
| ID | Funktion | Release | M |
|---|---|---|---|
| B01 | Seitenfolge je Produktteil (Umschlag, Inhalt, Beilage …) | 1.0 | M2/M9 |
| B02 | Seitenauswahl per Bereichsausdruck (`1-8, 13`, `gerade`, `ungerade`, `1-n/2`, `1, n`, jede k-te) und Filter; häufige Auswahlen als Schnellwahl im Kontextmenü | 1.0 | M9 |
| B03 | Leerseite, Duplizieren, Löschen, Reihenfolge umkehren, verschieben | 1.0 | M9 |
| B04 | Seiten ein-/ausschließen, Nutzung je Layout sichtbar | 1.0 | M9 |
| B05 | Automatische Drehung nach Format | 1.0 | M4 |
| B06 | Doppelseiten (Leseansicht) erkennen und in Einzelseiten teilen | 1.0 | M4/M9 |
| B07 | Leerseiten-Erkennung | 1.x | – |
| B08 | Gemischte Formate automatisch auf Layouts verteilen | 1.0 | M5 |
| B09 | Je Seite: Drehung, Skalierung, Versatz, Anker, Kopienzahl (übersteuert das Belegungsmuster) | 1.0 | M4/M9 |
| B10 | Trim-/BleedBox bearbeiten (Original sichtbar) | 1.0 | M4/M9 |
| B11 | Anschnitt erzeugen: Spiegeln/Strecken/Skalieren (vektorerhaltend) | 1.0 | M4 |
| B12 | Sonderfarben zusammenführen/umbenennen (Alias) | 1.x | – |

## C – Layouts & Produktarten
| ID | Funktion | Release | M |
|---|---|---|---|
| C01 | Broschüre Rückstichheftung (inkl. Vorfalz) | 1.0 | M4 |
| C02 | Klebebindung/Fadenheftung mit Falzbögen (Zusammentragen, Fräsrand) | 1.0 | M4 |
| C03 | Mehrere Falzbögen je Druckbogen; Lagen (mehrere Bogen, gesammelt und als Stapel gefalzt); Doppelnutzen | 1.0 | M4 |
| C04 | Kommen und Gehen | 1.x | – |
| C05 | JDF-Falzschema-Katalog + Falzsimulation | 1.0 | M4/M10 |
| C06 | Eigene Falzschemata (Wickel-, Leporello-, Altar-, Kreuzbruch-Kombinationen) | 1.0 | M4/M10 |
| C07 | Signaturplan-Optimierer (gemischte Falzbögen, Vakat-Strategie) | 1.0 | M5 |
| C08 | Bundzuwachs: Ausgleich durch Verschieben (Nullpunkt-Blatt wählbar, Standard äußerstes Blatt) oder Skalieren; Werte je Blatt aus einer Tabelle | 1.0 | M4 |
| C09 | Bundzuwachs automatisch aus Papierdicke und Faktor (optional π/2-Modell); Kalibrierhilfe berechnet den Faktor aus dem gemessenen Versatz des innersten Blatts | 1.0 | M4 |
| C10 | Mehrteiler: Umschlag als Einzelseiten oder Montagefläche, Klappen, live berechnete Rückenbreite mit Prüfung | 1.0 | M5 |
| C11 | Buchdecken-Rechner (Hardcover: Pappe, Einschlag, Falz) | 1.x | – |
| C12 | Falzprodukte ohne Bindung (Flyer) aus Montageseiten oder Einzelpaneelen, mit Falz- und Rillmarken | 1.0 | M4 |
| C13 | Kopfbindung (Kalender, Blöcke) mit Umklappen oder Wenden der Rückseite | 1.0 | M4 |
| C14 | Step & Repeat mit Auto-Fit (max. Nutzen) | 1.0 | M4 |
| C15 | Belegungsmuster für Vorder- und Rückseite im Nutzenraster (gleiche Seite, je Zeile/Spalte, Sequenz mit Kopien je Seite, Matrix; Rückseite als Duplex-Paar, gleiche Rückseite für alle Nutzen, leer oder eigene Matrix); letzter Bogen mit Leerstellen oder zyklisch aufgefüllt | 1.0 | M4 |
| C16 | Dutch Cut / gemischte Ausrichtung / zeilenweise Rotation automatisch | 1.0 | M4 |
| C17 | Etikettenbogen-Raster per Rand + Schrittweite, Bibliothek gängiger Raster | 1.0 | M4 |
| C18 | N-up fortlaufend (Z/N/frei), duplexgenau | 1.0 | M4 |
| C19 | Schneiden & Stapeln mit Stapelhöhe nach Einlegehöhe des Planschneiders, Leerplätze am Schluss oder verteilt, mehrere Einzelstücke je Nutzen (Nummer und Datensatz zählen je Stück), Reihenmodus für Schneid- und Rillautomaten | 1.0 | M4 |
| C20 | Kacheln/Poster mit Überlappung & Klebekante | 1.0 | M5/M10 |
| C21 | Freie Montage mit Ausrichten/Verteilen, Snapping und Mitschieben (keine Überlappung) | 1.0 | M4/M8 |
| C22 | Mehrere Produkte in einem Auftrag (Grundlage der Sammelform) | 1.0 | M2 |
| C23 | Sammelform automatisch (Rechteck-Nesting + Mengen/Auflagen) | 1.0 | M5/M10 |
| C23a | Sammelform in Blockbelegung: jede Form zerfällt in drei Schnittgängen (Streifen, Reihen, Nutzen), eine Reihe trägt nur ein Produkt in einer Lage; mehr Bogen sind dafür erlaubt | 1.0 | M5 |
| C24 | Mehrere Layouts je Auftrag, Seitenverteilung nach Seitenbereich und Format; Teilung nach Bogenzahl auf Layouts mit eigenem Bogen-Setup und Schema (z. B. Rest als 4-Seiter oder im Digitaldruck) | 1.0 | M5 |
| C25 | Layout-Vorschläge / Auto-Planung mit Kostenmodell | 1.0 | M5/M9 |
| C26 | Überschreibungen je Nutzen, nach dem Generator angewandt: gelten bei jeder Neuberechnung, einzeln rücksetzbar | 1.0 | M2/M4 |
| C27 | Freiform-Nesting (Stanzkonturen) | 2.x | – |
| C28 | Rollen-/Bahnplanung | 2.x | – |

## D – Bogen, Presse, Papier
| ID | Funktion | Release | M |
|---|---|---|---|
| D01 | Pressen-Bibliothek (Greifer, nicht druckbar, Min/Max, Perfektor, Duplex-Passerkorrektur) | 1.0 | M2 |
| D02 | Papier-Bibliothek (Laufrichtung, g/m², Dicke, Preis) | 1.0 | M2 |
| D03 | Laufrichtungsprüfung | 1.0 | M4 |
| D04 | Bogenformat-Presets & eigene Formate, Hoch/Quer/Auto | 1.0 | M2 |
| D05 | Auto-Bogengröße aus Nutzen | 1.0 | M4 |
| D06 | Einseitig, Schön/Wider, Umschlagen, Umstülpen, Perfektor, Umschlagen mit Drehen | 1.0 | M4 |
| D07 | Duplex-Wendeart je Presse (lange/kurze Kante) steuert die Rückseiten-Drehung | 1.0 | M4 |
| D08 | Platte (CTP) mit Plattenbezug, Ausgabe Platten- oder Bogenformat | 1.0 | M4 |
| D09 | Ergiebigkeit, Zuschuss, Druckauflage; Kosten je Form, Platte und Druck | 1.0 | M5 |
| D10 | Duplex-Passerkorrektur je Presse (Versatz, Drehung, Maßstab, Scherung) mit Passer-Testbogen | 1.0 | M5/M10 |

## E – Abstände & Anschnitt
| ID | Funktion | Release | M |
|---|---|---|---|
| E01 | StripCell-Parameter JDF-konform (Kopf/Fuß/Front, Bundsteg, Fräsrand, Vorfalz; Ausrichtung der Falzbögen Kopf an Kopf oder Kopf an Fuß) | 1.0 | M4 |
| E02 | Ränder/Stege berechnet oder fest, Zeilen-/Spaltenmaße einzeln, zentrieren | 1.0 | M4 |
| E03 | Anschnitt je Kante aus der Quelle (BleedBox) oder fester Wert, auch negativ (nach innen), mit Obergrenze; BleedBox in der Ausgabe | 1.0 | M4 |
| E04 | Anschnitt-Kappung an Stegmitte | 1.0 | M4 |

## F – Marken & Beschriftung
| ID | Funktion | Release | M |
|---|---|---|---|
| F01 | Schnittmarken (außen, zwischen Nutzen, je Nutzen) | 1.0 | M4 |
| F02 | Anschnitt-, Mittel-, Falzmarken, Trennlinien zwischen Nutzen | 1.0 | M4 |
| F03 | Flattermarken (Treppe je Falzbogen) | 1.0 | M4 |
| F04 | Passkreuze, Stil als Vorlage aus der Bibliothek (u. a. Kreuz, Kreis, Stern) | 1.0 | M4 |
| F05 | Seiten- & Greifermarken | 1.0 | M4 |
| F06 | Farbkontrollstreifen automatisch aus den verwendeten Prozess- und Sonderfarben, mit Tonwertstufen und Graubalken, oder als eingebundene PDF | 1.0 | M4 |
| F07 | Überdrucken, Freistellrand, Sonderfarben & Tönungen | 1.0 | M3 |
| F08 | Passermarken für Schneideplotter und Schneid-/Rillautomaten (Profile: Duplo, Kongsberg, Mimaki, Summa OPOS, Zünd, generisch) | 1.0 | M4 |
| F09 | Marken entlang einer Kante im Abstand (Ösen, Großformat) | 1.x | – |
| F10 | ISO-19593-1-Verarbeitungsebenen (Schnitt, Rillung, Perforation) | 1.x | – |
| F11 | Bogenbeschriftung mit Variablen | 1.0 | M4 |
| F12 | Textmarken (Umbruch, automatisches Verkleinern, Ausrichtung, Sonderzeichen und Symbole) | 1.0 | M4 |
| F13 | Schriftwahl (mitgeliefert oder System), Ersatzschriften, korrektes Shaping | 1.0 | M3 |
| F14 | Mehrere Schriftstile innerhalb eines Textes | 1.x | – |
| F15 | Nummerierung: Startwert, Schrittweite (negativ = absteigend), Endwert oder Anzahl, feste Stellenzahl, Präfix und Suffix; Drehung je Bogenseite | 1.0 | M4 |
| F16 | Barcodes und 2D-Codes in jeder Marke, statisch oder aus Datenfeldern: lineare (u. a. Code 128, GS1-128, EAN/UPC, Code 39, ITF, Codabar), gestapelte, 2D (u. a. Data Matrix, QR, PDF417, Aztec) und Postcodes; Umsetzung über libzint (ADR-010) | 1.0 | M3/M4 |
| F17 | PDF- und Bildmarken: Seite der Datei wählbar, unter oder über dem Seiteninhalt, auf der Rückseite gleich oder gespiegelt | 1.0 | M4 |
| F18 | Vektorformen (Linie, Rechteck, Ellipse) mit Kontur, Füllung und Farbe; zusammengesetzte Formen (z. B. Kreuz) und Streifen über die volle Bogenbreite oder -höhe als Vorlagen in der Bibliothek | 1.0 | M4 |
| F19 | Markensätze in Bibliothek | 1.0 | M2/M10 |
| F20 | Regelbasierte Sichtbarkeit (Ausdrücke) | 1.0 | M4 |
| F21 | Versatz und Inhalt einer Marke als Ausdruck über Bogen- und Falzbogenindex (z. B. `3mm * signature.index`) | 1.0 | M4 |
| F22 | Kollisionsprüfung Marke ↔ Inhalt/Druckbereich | 1.0 | M4 |
| F23 | Marken auf eigenen PDF-Ebenen (OCG) | 1.0 | M3 |

## G – Variable Daten
| ID | Funktion | Release | M |
|---|---|---|---|
| G01 | CSV/TSV-Datenquelle (Trennzeichen, Kodierung, Kopfzeile, Vorschau) | 1.0 | M5/M10 |
| G02 | XLSX-Datenquelle | 1.0 | M5 |
| G03 | Datenfelder in Text- und Barcode-Marken mit Formatierung, Bedingungen und Zeichenketten-Funktionen (Teilstrings) | 1.0 | M5 |
| G04 | Bild- oder PDF-Inhalt je Datensatz (Dateipfad aus einem Datenfeld) | 1.x | – |
| G05 | Streaming 100k+ Datensätze | 1.0 | M5 |
| G06 | Getrennte Ausgabe von Hintergrund und variablen Daten (zwei PDFs); die variable Datei trägt wahlweise keine festen Marken, die Schnittmarken oder alle | 1.0 | M5 |
| G07 | Datensatzprüfung als Feldstatistik: je Feld minimale und maximale Länge, leere und ungültige Werte (u. a. nicht kodierbare Barcode-Inhalte); Klick springt zum Datensatz | 1.0 | M10 |
| G08 | PDF/VT | 2.x | – |

## H – Prüfung & Vorschau
| ID | Funktion | Release | M |
|---|---|---|---|
| H01 | Live-Prüfung, Schweregrad je Meldung einstellbar | 1.0 | M4/M9 |
| H02 | Sprung zur Stelle + „Beheben“-Aktionen | 1.0 | M9 |
| H03 | Quell-Checks (ppi, RGB, Schriften, Transparenz/X-1a, Sonderfarbkonflikte) | 1.0 | M3 |
| H04 | Vorder+Rück nebeneinander, große Seitenzahlen | 1.0 | M8 |
| H05 | Leseansicht (Doppelseiten) | 1.0 | M8 |
| H06 | 3D-Falzvorschau | 1.0 | M10 |
| H07 | Exakte Ausgabevorschau (gerendert) | 1.0 | M10 |
| H08 | Separationen, Überdrucken, Farbauftrag/TAC (optionaler Worker) | 1.0 | M14/M15 |
| H09 | Maße-Overlay | 1.0 | M8 |
| H10 | Schnittplan-Ansicht | 1.0 | M10 |

## I – Ausgabe
| ID | Funktion | Release | M |
|---|---|---|---|
| I01 | PDF-Export mit Dateinamen-Muster und Ziel; Ergebnis optional in einer wählbaren Anwendung öffnen | 1.0 | M3/M10 |
| I02 | PDF/X-4 / X-1a, OutputIntent | 1.0 | M3 |
| I03 | Ausgabeprofile in Bibliothek | 1.0 | M2/M10 |
| I04 | Reproduzierbare (bitidentische) Ausgabe | 1.0 | M3 |
| I05 | Aufteilen (Bogen/Seite/Layout/n Bögen/Vorder-Rück), Reihenfolgen umkehren | 1.0 | M3 |
| I06 | Ausgabelage je Bogenseite: wie Bogen, Hochformat, Querformat oder freier Winkel; Drehung der Rückseite aus der Duplex-Wendeart der Presse, im Ausgabeprofil übersteuerbar (0° oder 180°) | 1.0 | M3 |
| I07 | Bögen über 5,08 m (200 in, PDF-Grenze ohne UserUnit) über UserUnit | 1.0 | M3 |
| I08 | Proofs: Leseexemplar, Ausschießmuster, Falzdummy | 1.0 | M6a |
| I09 | Auftragsbericht/Laufzettel | 1.0 | M6a |
| I10 | Trenn-/Deckblatt mit Auftragsdaten | 1.x | – |
| I11 | JDF 1.7 / XJDF 2.x | 1.0 | M6a |
| I12 | CIP3 PPF (Schnitt/Falz; Farbzonen-Vorschau mit optionalem Worker) | 1.0 | M6a/M14 |
| I13 | Schnittdaten DXF/SVG/CSV, CutContour-Ebene, Guillotine-Schnittplan; Ziel: Planschneider-Steuerungen mit CIP3- und JDF-Import | 1.0 | M5/M6a |
| I14 | Direktdruck an Drucker | 2.x | – |

## J – Automatisierung
| ID | Funktion | Release | M |
|---|---|---|---|
| J01 | CLI mit dem vollen Funktionsumfang der Oberfläche, `--json` | 1.0 | M6a |
| J02 | Job-JSON-Schema als Integrations-API | 1.0 | M2/M6a |
| J03 | Vorlagen-Parameter und Eingangszuordnung (Dateien/Seiten → Teile) | 1.0 | M2/M12 |
| J04 | Hotfolder (Einzel/Batch), Post-Aktionen, Fehlerpfad, Protokoll | 1.0 | M12 |
| J05 | Hotfolder: Journal, Wiederanlauf, Polling für Netzlaufwerke, Aufbewahrungsfristen | 1.0 | M12 |
| J06 | Hotfolder als OS-Dienst mit Statusanzeige im Infobereich | 1.0 | M12 |
| J07 | Dateinamen-Variablen | 1.0 | M12 |
| J08 | Sidecar-Datei (JSON) je Eingangsdatei: Vorlage, Parameter, Seitenauswahl, Ziel; JSON-Schema in `schema/` | 1.0 | M12 |
| J09 | Vorlage mit automatischer Planung: Hotfolder wählt Bogen und Schema selbst | 1.0 | M5/M12 |
| J10 | Hotfolder-Verkettung als Post-Aktion (mehrstufige Abläufe) | 1.0 | M12 |
| J11 | Einstellungen sichern/wiederherstellen, Team-Bibliotheksordner | 1.0 | M11 |
| J12 | REST-API, Skripting, Plugins, Workflow-Anbindung (Konnektor für Hotfolder, CLI und JSON-Schnittstelle), JDF-Eingang/JMF | 2.x | – |

## K – Oberfläche & Plattform
| ID | Funktion | Release | M |
|---|---|---|---|
| K01 | Windows, macOS, Linux | 1.0 | M1/M13 |
| K02 | Dateizuordnung, Einzelinstanz, PDF auf App-Icon | 1.0 | M11 |
| K03 | Sprachen: DE/EN zu 1.0, weitere über Weblate | 1.0+ | M13 |
| K04 | Dezimalkomma und regionale Formate in allen Feldern | 1.0 | M2/M7 |
| K05 | Arbeitsbereiche, Docking, Popout, Fokusmodus | 1.0 | M7 |
| K06 | Zweites Fenster / zweiter Monitor mit synchronem Zustand | 1.0 | M7 |
| K07 | Mehrere Aufträge in Tabs | 1.0 | M7 |
| K08 | Dunkel/Hell/System/Hoher Kontrast, HiDPI, UI-Skalierung live | 1.0 | M7 |
| K09 | Befehlspalette inkl. Einstellungs-, Panel-, Bogensuche | 1.0 | M7 |
| K10 | Belegbare Kürzel, Keymap-Presets mit Import/Export, angeheftete Befehle in der Befehlspalette | 1.0 | M7 |
| K11 | Einheiten-Mathe in allen Zahlenfeldern | 1.0 | M2/M7 |
| K12 | Undo/Redo + Verlauf-Panel | 1.0 | M2/M9 |
| K13 | Hilfslinien, Snapping, Ausrichthilfen mit Abstandsanzeige | 1.0 | M8 |
| K14 | Maße im Canvas inline editierbar, Stege ziehen | 1.0 | M8 |
| K15 | Lineal-Ursprung wählbar | 1.0 | M8 |
| K16 | Offline-Kontexthilfe (`F1`), Tour, Beispielaufträge | 1.0 | M11 |
| K17 | Datenschutz: Cache leeren/abschalten, Aufbewahrungsfristen | 1.0 | M11/M12 |
