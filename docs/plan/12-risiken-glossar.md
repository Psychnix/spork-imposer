# 12 – Risiken, offene Punkte, Glossar

## 12.1 Risiken
| # | Risiko | W/A | Gegenmaßnahme |
|---|---|---|---|
| R1 | qpdf-C++-Build (cxx, statisch) auf 3 OS zu aufwendig/fragil | L/H | Bau ohne CMake über die cc-Crate, Quellen im Repo (ADR-018; Linux-Probebau am 2026-12-06 erfolgreich); Spike in M1 mit Entscheidungstor; Fallback lopdf + eigene Konvertierung |
| R2 | Rust-GUI-Toolkits weniger ausgereift (Docking, Texteingabe, große Canvas-Flächen) | M/M | Toolkit-Spike mit zwei Kandidaten und festen Kriterien in M1 (ADR-013); Canvas-Kern ohne Toolkit-Abhängigkeit (`spork-canvas`); Rückfall: der andere Kandidat |
| R3 | PDF-Randfälle (defekte Dateien, exotische Strukturen) führen zu falscher Ausgabe | H/H | qpdf-Reparatur, Fuzzing, QR-Orakel, Realkorpus in M14, „nie rastern/konvertieren“-Regel |
| R4 | PDFium-Prebuilt-Binaries (Verfügbarkeit, Versionen, Lizenzdateien) | L/M | Version pinnen, Checksummen, Lizenz-Notices; Worker-Abstraktion erlaubt Austausch |
| R5 | AGPL-Komponente (MuPDF) „infiziert“ Hauptprogramm | L/H | Strikte Prozessgrenze, eigener Crate, `cargo deny`-Regel; keine Rechtsberatung – vor 1.0 juristisch prüfen lassen (Empfehlung) |
| R6 | Falzkatalog/JDF-Semantik fehlerhaft interpretiert | M/H | Simulation vs. Katalog als Orakel; XSD-Validierung; Feedback von Druckereien in der Beta |
| R7 | Code-Signierung (Apple 99 USD/Jahr; SignPath-Antrag) | M/M | Früh beantragen (M13); unsignierte Builds mit Anleitung als Übergang |
| R8 | ICC-Profile: Weitergabe-Lizenzen (z. B. ECI) unklar | M/L | Keine Profile mitliefern; Benutzer wählt eigene; Systempfade durchsuchen |
| R9 | Scope-Creep durch 2.x-Wünsche | H/M | Feature-Katalog (Kap. 02) mit Release-Zuordnung ist verbindlich; Änderungen nur per ADR |
| R10 | Sonnet-UI-Qualität/Konsistenz | M/M | Prototyp (M1), Opus-Specs und Canvas-Kern (M6b), Designsystem + Komponenten-Galerie, visuelle Tests, Opus-UX-Audit (M14) |
| R11 | Fremdmaterial mit unklaren Rechten (Code, Schriften, Icons, Bilder, Beispieldateien, Katalog- und Rasterdaten wie Falzschemata oder Etikettenraster) | L/H | Lizenz-Policy 9.5 (`cargo deny`); Quelle und Lizenz je Datei (`fixtures/CORPUS.md`, Drittsoftware-Hinweise); fremde Dateiformate nur nach veröffentlichter Spezifikation (8.8) |
| R12 | Performance bei sehr großen Jobs (VDP 100k, 2 GB) | M/M | Streaming, Budgets in CI, Nightly mit großen Dateien |
| R13 | Typst als Bibliothek zu groß/instabile API | M/L | Version pinnen; Fallback eigener Bericht-Builder |
| R14 | Kontextverlust zwischen Sitzungen | M/M | Plan in kleinen Dateien, STATUS.md, Wiedereinstiegs-Protokoll 10.6, Specs |
| R15 | Zweites Fenster im gewählten Toolkit nicht tragfähig | M/M | Teil des Toolkit-Spikes in M1; der Zustand liegt in der Session, Fenster sind nur Ansichten |
| R16 | Vorschau weicht farblich vom Druck ab (PDFium ohne Farbmanagement und Überdrucken) | H/M | fester Hinweis an der Vorschau; Separations-Worker; nie als Proof bewerben |
| R17 | PDF/X-Kennung ohne echte Konformität | M/H | Kennung nur nach Voraussetzungsprüfung; vollständiger PDF/X-Preflight der Beispielausgaben (Release-Checkliste 9.7) |
| R18 | CI-Minuten bei privatem Repo | erledigt | Repo öffentlich, Standard-Runner auf allen drei Systemen kostenlos (9.5, 12.2 Nr. 6) |
| R19 | Windows und macOS sind in der Cloud-Umgebung nicht direkt testbar | H/M | CI auf allen drei Systemen bei jedem PR, Spike-Programme zum Herunterladen; Windows 10 testet der Projektinhaber, macOS ein Mac-Tester (CI-Runner haben keine echte Grafikkarte und kein Windows 10, 9.5). macOS-Versionen unter der des Mac-Testers nur über das Deployment-Target 13.0 abgesichert (1.5) |
| R20 | Das UI-Konzept gefällt in echt nicht (bisher nur Text) | M/H | Prototyp in M1, Abnahmepunkte 1 und 3 |
| R21 | Datenschutz bei variablen Daten (Cache, Protokolle, erledigte Dateien) | M/H | 3.6, Aufbewahrungsfristen 8.3, keine Inhalte in Protokollen |
| R22 | Kunden-PDF bringt einen Parser zum Absturz oder Hänger | M/H | Prozessisolation (ADR-014), Zeit- und Speicherlimits, Fuzzing |
| R23 | Engine-Schnittstelle passt nicht zum Bedarf der Oberfläche (UI kommt spät) | M/M | Durchstich-Viewer in M4, Canvas-Kern und Specs von Opus in M6b, Engine-Backlog |
| R24 | Barrierefreiheit (Screenreader) in Rust-GUIs lückenhaft | M/H | Kriterium 5 im M1-Tor; AccessKit-Abfragen in den Tests; Struktur-Panel als Canvas-Alternative; Screenreader-Durchgang je Release |
| R25 | Fachliche Fehler, die kein Test findet (z. B. falsche Annahme über eine Falzart) | M/H | Abnahmepunkt 2 mit echten Aufträgen, Beta bei Druckereien, Falzdummy zum Ausdrucken |

## 12.2 Offene Punkte (vor dem jeweiligen Meilenstein klären)
1. Apple-Developer-Account & Code-Signing (Projektinhaber) – vor M13.
2. Beta-Tester (Druckereien) – vor M15.
3. Pictogramm-Lizenz (GPL vs. CC-BY-SA) – M13.
4. Juristische Kurzprüfung AGPL-Worker-Trennung – vor M15.
5. ~~Wahl des GUI-Toolkits (egui oder Slint, einschließlich Mehrfenster): Entscheidung mit dem Projektinhaber am Abnahmepunkt 1 – Ergebnis ADR-013.~~ **Geklärt 2026-12-06:** egui mit `egui_dock`, mehrere Fenster über eframe-Viewports (ADR-0013).
6. Sichtbarkeit des Repos: öffentlich, entschieden vor M1 (kostenlose CI auf allen drei Systemen, Voraussetzung für die Signierung).
7. ~~Welche Betriebssysteme stehen beim Projektinhaber für manuelle Tests bereit (Windows, macOS, Linux)? – vor M1.~~ **Geklärt 2026-12-06:** Windows 10 testet der Projektinhaber selbst, macOS ein Mac-Tester, Linux läuft über die Cloud-Umgebung und die CI; die CI läuft bei jedem PR auf allen drei Systemen (9.5). Unterstützte Systeme: 1.5.
8. Lizenzform: Der Plan nimmt „GPL-3.0 **oder später**“ an. Bitte bestätigen oder auf „nur 3.0“ ändern – vor dem ersten öffentlichen Release.
9. Echte, anonymisierte Testaufträge aus der Praxis für Abnahmepunkt 2 – vor M5.
10. ~~Wie sieht die Zielumgebung für Hotfolder aus (Netzlaufwerk, Windows-Server)? – vor M12.~~ Bestätigt am 2026-12-28: die Annahme aus `hotfolder.md` 13 (H4) gilt; Schwerpunkt ist Windows als Dienst mit SMB-Freigaben (UNC-Pfade).

## 12.3 Glossar DE ↔ EN (verbindliche UI-Terminologie)
| Deutsch | English | Kurz erklärt |
|---|---|---|
| Ausschießen | Imposition | Seiten so auf Druckbögen anordnen, dass nach Druck/Falz/Schnitt die richtige Reihenfolge entsteht |
| Auftrag / Job | Job | Eine Spork-Datei mit Quellen, Teilen, Layouts |
| Durchstich-Viewer | Spike-through viewer | Einfache App aus M4: PDF öffnen, Vorlage wählen, Bögen ansehen, exportieren; dient der Sichtprüfung der Engine |
| Produkt | Product | Ein Endprodukt des Auftrags mit Endformat, Bindung und Auflage; besteht aus Teilen |
| Produktteil (Teil) | Part | Umschlag, Inhalt, Beilage … |
| Layout (Ausschießschema) | Layout | Anordnungsregel für Seiten auf Bögen |
| Druckbogen (Bogen) | (Press) sheet | Physischer Bogen |
| Form | Plate set / Form | Druckform (eine je Bogenseite, bei Umschlagen eine für beide) |
| Nutzen | Slot / Up / Cell | Platz für eine Seite auf dem Bogen |
| Belegungsmuster | Fill pattern | Regel, welche Seite in welchem Nutzen steht |
| Step & Repeat | Step and repeat | Dieselbe Seite (oder ein Muster) in allen Nutzen eines Rasters, so viele wie auf den Bogen passen |
| Freie Montage | Free placement | Nutzen von Hand gesetzt und gedreht, ohne Raster oder Falzschema |
| Ausrichthilfen | Alignment guides | Beim Ziehen eingeblendete Linien an Kanten und Mitten benachbarter Objekte, mit Abstandsanzeige |
| Falzbogen / Signatur | Signature | Gefalzter Bogenteil, der eine Lage des Produkts bildet |
| Falzschema | Fold scheme | Falzfolge, z. B. F16-7 (JDF/CIP4) |
| Folio-, Quart-, Oktavbogen | Folio, quarto, octavo signature | Falzbogen mit 4, 8 oder 16 Seiten (ein, zwei oder drei Falze im rechten Winkel) |
| Endformat | Finished (trim) size | Format nach dem Beschnitt |
| Anschnitt | Bleed | Über den Beschnitt hinausgehender Inhalt |
| Beschnitt (Kopf/Fuß/Front) | Trim (head/foot/face) | Wegzuschneidender Rand |
| Steg (Bund-/Kopfsteg) | Gutter (spine/head) | Abstand zwischen Nutzen |
| Fräsrand | Milling / grind-off | Abfräsung bei Klebebindung |
| Vorfalz | Lip | Überstand für Sammelhefter |
| Bundzuwachs / Verdrängung | Creep / Shingling | Ausgleich der Blattdicke im Bund |
| Greiferrand | Gripper margin | Nicht bedruckbarer Rand an der Greiferkante |
| Anlage / Seitenmarke | Side lay | Seitliche Anlagekante |
| Schön- und Widerdruck | Sheetwise | Vorder- und Rückseite mit eigenen Formen |
| Umschlagen | Work and turn | Wenden um vertikale Achse, gleiche Form |
| Umstülpen | Work and tumble | Wenden um horizontale Achse, gleiche Form |
| Perfektor | Perfecting | Schön/Wider in einem Durchgang |
| Druckart | Work style | Wie ein Bogen bedruckt wird: Schöndruck allein, Schön- und Widerdruck, Umschlagen, Umstülpen oder Perfektor (D06) |
| Rückstichheftung | Saddle stitch | Ineinandergesteckte Bögen, im Falz geheftet |
| Klebebindung | Perfect binding | Zusammengetragene Falzbögen, Rücken gefräst & geklebt |
| Fadenheftung | Section sewing | Genähte Falzbögen |
| Kopfbindung | Head binding | Bindung an der Oberkante (Kalender, Blöcke); Rückseite umgeklappt (180° gedreht) oder gewendet (Seite N+1−i, ohne Zusatzdrehung) |
| Zusammentragen / Ineinanderstecken | Gathering / Inserting | Sammelarten |
| Sammelform | Gang run | Mehrere Aufträge auf einem Bogen |
| Belegung | Gang pattern | Welche Einträge einer Sammelform wie oft und wo auf einem Bogen stehen; jede Belegung wird eine eigene Form mit eigener Auflage |
| Packer | Packer | Verfahren, das Rechtecke nacheinander auf einen Bogen setzt (MaxRects, Skyline, Guillotine) |
| LP-Relaxierung | LP relaxation | Das Auflagenproblem der Sammelform ohne ganze Zahlen; seine Lösung ist eine untere Schranke und der Ausgangspunkt der Rundung |
| Formkosten | Form cost | Kosten einer weiteren Form in Bogen (Einrichten, Platten); die Sammelform wägt sie gegen gesparte Bogen ab |
| Blockbelegung | Block arrangement | Belegung einer Sammelform, die in drei Schnittgängen zerfällt: durchgehende Schnitte teilen den Bogen in Streifen, Schnitte quer dazu jeden Streifen in Reihen, Schnitte quer zu den Reihen in Nutzen. Eine Reihe trägt nur ein Produkt in einer Lage; die Reihen eines Produkts liegen als Block mit denselben Spalten übereinander |
| Schnittgang | Cutting stage | Alle Schnitte einer Richtung, bevor der Stapel gedreht wird |
| Überproduktion | Overrun | Was über die bestellte Menge eines Eintrags hinaus entsteht |
| Schneiden & Stapeln | Cut & stack | Fortlaufende Nummernfolge über Stapel |
| Reihenmodus | Row mode | Schneiden & Stapeln mit n Nutzenreihen je Bogen, fortlaufend belegt, für Schneid- und Rillautomaten |
| Kacheln | Tiling | Großes Motiv auf mehrere Bögen |
| Kachelzelle | Tile cell | Teil des Posters, den eine Kachel nach dem Zusammensetzen sichtbar zeigt |
| Überlappung | Overlap | Streifen, den eine Kachel über ihre Zellgrenze hinaus zeigt, damit Nachbarkacheln ohne Lücke aneinanderpassen |
| Klebekante | Glue edge | Kante einer Kachel, deren Überlappungsstreifen unter die Nachbarkachel geklebt wird |
| Ausrichtungsmarke | Alignment mark | Strich auf der Überlappung, an dem die Kante der Nachbarkachel angelegt wird |
| Schnittmarken | Crop marks | Markieren den Beschnitt |
| Passkreuze | Registration marks | Passerkontrolle |
| Flattermarken | Collating marks | Treppenmarken am Rücken zur Lagenkontrolle |
| Farbkontrollstreifen | Color bar | Messfelder |
| Registerfarbe | Registration color | Auf allen Auszügen (`Separation /All`) |
| Markenanker | Mark anchor | Bezug einer Marke: Bogen, Platte, druckbarer Bereich, Block, Nutzen, Bundrücken, Falz- oder Schnittlinie |
| Nummerierung | Numbering | Fortlaufende Nummer je Stück in Druck- bzw. Stapelreihenfolge |
| Variable Daten (VDP) | Variable data (VDP) | Druck, bei dem jedes Stück Inhalte aus einem eigenen Datensatz trägt, z. B. Namen, Adressen, Codes (5.17) |
| Datenquelle | Data source | CSV-, TSV- oder XLSX-Datei mit den Datensätzen für variable Daten (5.17) |
| Datensatz | Record | Eine Zeile der Datenquelle; ein Stück trägt einen Datensatz (5.17) |
| Datenfeld | Data field | Eine Spalte der Datenquelle mit ihrem Namen, in Marken als `{data.Name}` (5.17) |
| Stück | Piece | Ein fertiges Einzelteil; ein Nutzen kann mehrere Stücke tragen, Nummer und Datensatz zählen je Stück (5.7, 5.17) |
| Hintergrund | Background | Bei getrennter Ausgabe alles außer den variablen Marken, für Vordrucke oder den Hintergrund-Speicher der Druckmaschine (5.17) |
| Bogenumriss | Sheet outline | Was die Ausgabeplanung von einem Bogen braucht (Papier, Platte, Arbeitsweise, Rückseite, Ausbeute, variable Daten), bekannt ohne den Bogen zu platzieren (5.17) |
| Streaming-Kopf | Stream header | Was die Komposition vor dem ersten Bogen braucht: benutzte Quellseiten, Markendateien, ob Marken und Schnittlinien vorkommen, längste Medienkante (5.17) |
| Freistellrand | Knockout margin | Ausgesparter Rand um eine Marke; dort bleibt das Papier in allen Auszügen frei |
| Laufrichtung | Grain direction | Faserrichtung des Papiers |
| Vakatseite | Blank page | Leerseite |
| Leseexemplar | Reader proof | PDF der Endseiten in Lesereihenfolge als Doppelseiten, beschnitten, ohne Marken |
| Ausschießmuster | Imposition proof | Schemazeichnung jeder Bogenseite mit Seitenzahlen in Leserichtung, Schnitt- und Falzlinien, ohne Seiteninhalt |
| Falzdummy | Folding dummy | Ausschießmuster zum beidseitigen Ausdrucken und Falten von Hand; prüft Seitenfolge und Köpfe vor dem Druck |
| Auftragsbericht / Laufzettel | Job report / Job ticket | Begleitdokument zum Auftrag: Daten, Bogen, Schemata, Schnittplan, Meldungen, Quellen mit Prüfsummen |
| Schnittblock | Cut block | Rechteck auf dem Bogen, das nach dem Schneiden als ein Stück übrig bleibt (JDF `CutBlock`, CIP3 `CutBlock`) |
| Falzkatalog | Fold catalog | Liste der Falzschemata F2-1 bis F64-2 aus der JDF-Spezifikation mit Seitenbelegung je Zelle |
| Platte / Plattenbezug | Plate / Plate offset | CTP-Ausgabe |
| Duplex-Passerkorrektur | Duplex registration correction | Ausgleich des Passerversatzes zwischen Vorder- und Rückseite im Digitaldruck; Werte je Presse aus dem Passer-Testbogen |
| Lage | Section / Quire | Ein oder mehrere Bogen, gesammelt und als Stapel gefalzt (Einzel-, Zweier-, Dreierlage) |
| Signaturplan | Signature plan | Welche Falzschemata in welcher Reihenfolge die Seiten eines Teils aufnehmen; „Auto“ wählt sie nach Gewichten |
| Kleine Lage | Small signature | Lage mit weniger Seiten als die größte Lage des Plans; ihr Platz ist Ende, Mitte oder Anfang |
| Ergiebigkeit | Yield | Exemplare je Druckbogen |
| Zuschuss | Overs / Makeready allowance | Zusätzliche Bogen für Einrichten und Ausschuss |
| Planschneidemaschine | Guillotine (cutter) | Schneidet einen Bogenstapel mit geradem Messer ganz durch |
| Schnittplan | Cut plan | Folge der Schnitte, die einen Bogen in seine Nutzen zerlegt, mit Maßen ab Sattel und Wendungen |
| Sattel | Back gauge | Anschlag der Planschneidemaschine, an dem der Stapel liegt; das Maß ab Sattel ist der Abstand zum Messer |
| Randschnitt | Trim cut | Schnitt, der den Rand des Bogens bis an die Nutzen abtrennt |
| Wendung (Schneiden) | Turn (cutting) | Drehen des Stapels um 90°, um in der anderen Richtung zu schneiden |
| Druckauflage | Run length | Zu druckende Bogenzahl inklusive Zuschuss |
| Doppelnutzen | Two-up production | Derselbe Falzbogen zweimal auf dem Druckbogen |
| Kommen und Gehen | Come-and-go | Zwei Exemplare Kopf an Fuß in einem Durchgang |
| Montagefläche | Spread | Mehrere Seiten als eine gelieferte Fläche, z. B. Umschlag mit Rücken |
| Doppelseite (Leseansicht) | Reader spread | Zwei Seiten, die als eine PDF-Seite nebeneinander geliefert werden; „Doppelseiten teilen“ macht daraus zwei logische Seiten (5.22) |
| Paneel | Panel | Teilfläche eines Falzprodukts zwischen zwei Falzen; eingeschlagene Paneele sind schmaler (5.21) |
| Montageseite | Flat artwork | Seite, die die ganze Außen- oder Innenseite eines Falzprodukts zeigt (5.21) |
| Einzelpaneel | Single panel | Seite, die nur ein Paneel eines Falzprodukts zeigt; die Falzsimulation ordnet sie zum offenen Bogen (5.21) |
| Wickelfalz / Zickzackfalz | Roll fold / accordion fold | Parallelfalze in dieselbe Richtung (eingewickelt) bzw. abwechselnd hin und her |
| Altarfalz | Gate fold | Die beiden Außenpaneele schlagen zur Mitte ein |
| Kreuzfalz | Cross fold | Zweiter Falz quer zum ersten |
| Seitensteg | Fore-edge gutter | Abstand zwischen den Vorderkanten zweier benachbarter Nutzen |
| Bundsteg | Spine gap | Abstand zweier Seiten am Bund eines Falzbogens, bei Klebebindung zuzüglich Fräsrand |
| Schnittsteg | Cut gutter | Abstand zwischen zwei Falzbogen auf demselben Druckbogen, der beim Trennschnitt wegfällt |
| Kopf an Kopf / Kopf an Fuß | Head to head / head to foot | Stellung benachbarter Seiten oder Falzbogen: Köpfe treffen sich, oder Kopf trifft Fuß |
| Talfalz / Bergfalz | Valley fold / mountain fold | Falz, der zum Betrachter hin (Tal) oder von ihm weg (Berg) knickt; die Rückseite sieht das Gegenteil |
| Druckbarer Bereich | Printable area | Papier ohne nicht druckbare Ränder und Greiferrand |
| Blockausrichtung | Block alignment | Lage des Nutzenblocks im druckbaren Bereich: zentriert, an Greifer, an Anlage oder mit Versatz |
| Schöndruckhälfte / Widerdruckhälfte | Work half / turned half | Beim Umschlagen und Umstülpen die beiden Hälften der gemeinsamen Form: Vorderseiten und die gespiegelt danebenstehenden Rückseiten |
| Gemischte Drehung (Dutch Cut) | Dutch cut | Nutzenblock in einer Drehung, Restfläche mit um 90° gedrehten Nutzen gefüllt |
| Schrittweite | Pitch | Abstand von Nutzen zu Nutzen wie in Datenblättern von Etikettenbögen |
| Bogenausnutzung (Nutzung) | Sheet utilisation | Anteil der Bogenfläche, den Nutzen samt Anschnitt belegen |
| Arbeitsbereich | Workspace | Gespeichertes Panel-Layout für eine Aufgabe (7.3) |
| Befehlspalette | Command palette | Suchfeld für alle Befehle, Einstellungen, Panels und Bögen (`Strg+K`) |
| Inspector | Inspector | Panel mit den Feldern des gewählten Objekts (7.1 Nr. 4) |
| Pfadzeile | Path bar | Zeile im Inspector, die das bearbeitete Objekt nennt („Layout 1 › Bogen 3 › Nutzen 5“) |
| Vorlagenparameter | Template parameter | Benannter Wert einer Vorlage (Länge, Zahl, Auswahl, Asset …), der beim Anlegen oder Anwenden abgefragt wird und an Feldern des Auftrags gebunden ist (7.5) |
| Freigeben | Share (as parameter) | Ein Feld im Inspector zum Vorlagenparameter machen oder einem bestehenden zuordnen; das Feld trägt dann das Abzeichen des Parameters (7.5) |
| Vorlagen-Galerie | Template gallery | Reiter „Vorlagen“ der Bibliothek: Karten der Vorlagen, Formular der Parameter, „Neu“ oder „Anwenden“ (7.4) |
| Herkunftssymbol | Provenance marker | Zeigt, woher ein Feldwert kommt: berechnet, manuell, aus Vorlage, geerbt, mit Prüfmeldung (7.1 Nr. 5) |
| Design-Token | Design token | Benannter Gestaltungswert (Farbe, Abstand, Schriftgröße), den alle Bausteine verwenden |
| Andocken | Docking | Panels an Fensterränder, in Reiter oder in eigene Fenster ziehen und so anordnen (7.3) |
| Trennbalken | Splitter | Verschiebbare Grenze zwischen zwei angedockten Panels |
| Bedienhilfen-Baum | Accessibility tree | Baum aus Rollen, Namen und Werten aller Bedienelemente, den Bildschirmleser und Oberflächentests lesen |
| Immediate Mode | Immediate mode | Bauart eines GUI-Toolkits, das die Oberfläche in jedem Bild neu aus dem Programmzustand aufbaut (egui, ADR-0013) |
| Einblendung | Overlay | Einzeln schaltbare Hilfsdarstellung im Canvas, z. B. Maße, Schnittlinien, Greiferrand (7.5) |
| Canvas-Kern | Canvas core | Crate `spork-canvas` ohne Toolkit: Koordinaten, Szene, Treffertest, Fangen und Gesten; liefert Wirkungen, die die App ausführt (Spec `canvas`) |
| Bogen-, Welt-, Bildschirmkoordinaten | Sheet, world, screen coordinates | Koordinaten im Canvas: auf dem Papier einer Bogenseite (pt), auf der Fläche mit allen angezeigten Seiten (pt), in logischen Pixeln der Canvas-Fläche |
| Durchscheinend | See-through | Ansicht, die die Rückseite blass unter der Vorderseite zeigt, so wie sie nach Umschlagen oder Umstülpen liegt |
| Treffertest | Hit test | Ermittelt, welches Element unter dem Zeiger liegt: Griff vor Marke, Hilfslinie, Steg, Nutzenblock, Nutzen und Bogen |
| Griff | Handle | Ziehpunkt an Ecke oder Kantenmitte eines gewählten Nutzens der freien Montage; der Drehgriff liegt über der Oberkante |
| Hilfslinie | Guide | Waagerechte oder senkrechte Linie eines Layouts, aus dem Lineal gezogen; Nutzen und Marken rasten an ihr ein; sperrbar; wirkt nicht auf die Ausgabe |
| Fangen | Snapping | Einrasten einer gezogenen Kante oder Mitte an Hilfslinien, Nutzen, Papier, Mitten oder druckbarem Bereich innerhalb einer Toleranz in Pixeln; `Strg` schaltet es beim Ziehen ab |
| Gummiband | Rubber band | Rechteck, das beim Ziehen auf freier Fläche Nutzen wählt |
| Ziehschwelle | Drag threshold | Weg in Pixeln, ab dem ein Druck auf die Maustaste als Ziehen gilt und eine Transaktion beginnt; darunter ist es ein Klick |
| Geste | Gesture | Ein Bedienvorgang im Canvas vom Drücken bis zum Loslassen; ändert er den Auftrag, ist er genau ein Schritt im Verlauf |
| Kachel-Dienst | Tile service | Teil der App, der Seitenbilder in Detailstufen und Kacheln direkt bei den Render-Workern anfordert, zwischenspeichert und als GPU-Texturen bereitstellt; Pixel gehen nie durch die Session |
| Detailstufe | Level of detail (LOD) | Auflösungsstufe eines Seitenbilds: 128, 512 oder 2048 px längste Kante, darüber Kacheln von 512 px |
| Hover-Karte | Hover card | Kleine Karte mit den Daten eines Nutzens oder einer Marke, die nach kurzer Ruhe des Zeigers erscheint |
| Mini-Navigator | Mini navigator | Verkleinerte Übersicht der angezeigten Bogenseiten mit dem sichtbaren Ausschnitt, unten rechts im Canvas |
| Inline-Maß | Inline dimension | Bemaßung im Canvas, die sich per Doppelklick als Zahlenfeld bearbeiten lässt |
| Mitschieben | Push neighbours | Option der freien Montage: angrenzende Nutzen weichen beim Verschieben aus, sodass keine Überlappung entsteht |
| Raster-Griff | Grid handle | Griff am Blockrahmen eines Rasters; Ziehen fügt Spalten oder Zeilen hinzu oder entfernt sie |
| Ausgabevorschau | Output preview | Bogen genau so gerendert, wie die Ausgabe-PDF ihn zeigt: Geometrie exakt, Farbe nur näherungsweise (U9) |
| Hauptfläche | Main area | Mittlere Zone des Fensters mit dem Hauptpanel des Arbeitsbereichs (Canvas, Ausgabevorschau, Seiten groß); lässt sich nicht schließen |
| Fokusmodus | Focus mode | Blendet alle Docks aus, sodass nur die Hauptfläche bleibt; `Umschalt+Leertaste` schaltet um |
| Eigenes Fenster (Popout) | Popout | Panel in einem eigenen Fenster des Systems; schließt man das Fenster, dockt das Panel an seiner letzten Stelle an |
| Keymap | Keymap | Zuordnung von Tastenkürzeln zu Befehlen: Preset „Standard“, Preset „Ohne Einzeltasten“ oder eine eigene Datei |
| Toast | Toast | Kurze Meldung unten rechts über der Statusleiste; Information und Erfolg verschwinden nach einigen Sekunden, Fehler bleiben bis zum Schließen |
| Aufgaben-Center | Task center | Panel mit allen Hintergrundaufgaben (Analyse, Export, Vorschläge …) mit Fortschritt, Abbrechen und Ergebnis |
| Komponenten-Galerie | Component gallery | Entwicklerprogramm, das jeden Baustein der Oberfläche in allen Zuständen, Themen und Skalierungen zeigt; Grundlage der Bild-Snapshots |
| Wiederherstellungsdatei | Recovery file | Regelmäßig geschriebene Kopie eines Auftrags mit ungespeicherten Änderungen; nach einem Absturz bietet die App sie beim Start an |
| Paket | Package | Datei `.sporkpack` mit Auftrag, Quellen, Datenquelle und eingebetteten Vorgaben, zum Weitergeben oder Archivieren |
| Diagnosepaket | Diagnostic package | Zip mit Version, System, Protokollen und Einstellungen für eine Fehlermeldung; ohne Auftragsinhalte, Zugangsdaten und Umgebungsvariablen |
| Einstellungssicherung | Settings backup | Datei `*.spork-settings` mit den gewählten Teilen aus Einstellungen, Tastenkürzeln, Arbeitsbereichen und Benutzer-Bibliothek, zum Wiederherstellen auf diesem oder einem anderen Rechner |
| Hilfe-Anker | Help anchor | Kennung eines Panels, einer Sektion oder eines Felds, mit der `F1` die passende Stelle im Handbuch öffnet |
| Einzelinstanz | Single instance | Je Benutzer läuft eine App; eine zweite übergibt ihre Dateien an die erste und endet |
| Erst-Start | First run | Seite beim ersten Programmstart mit Sprache, Einheiten, Thema, Tastenkürzeln, Standard-Presse und -Papier |
| Hotfolder | Hot folder | Überwachter Eingangsordner: abgelegte Dateien werden nach einer Vorlage ohne Bedienung ausgeschossen und exportiert (Dienst `spork-hotfolderd`) |
| Sidecar-Datei | Sidecar file | `<name>.spork.json` neben einer Eingangsdatei mit Parametern für diesen einen Auftrag; kann keine Aktionen auslösen |
| Dateinamen-Variable | Filename variable | Benannte Gruppe eines regulären Ausdrucks auf den Dateinamen, die einen Vorlagenparameter setzt, z. B. die Auflage aus `flyer_5000.pdf` |
| Dateigruppe | File group | Mehrere Eingangsdateien, die ein Hotfolder zu einem Auftrag zusammenfasst |
| Stabilitätserkennung | Stability detection | Prüfung, ob eine Eingangsdatei fertig geschrieben ist: Größe und Änderungszeit bleiben über mehrere Prüfungen gleich |
| Journal | Journal | Datei des Hotfolder-Dienstes, die jeden Eingang mit seinem Zustand führt; nach einem Absturz läuft Unterbrochenes erneut, Fertiges nie doppelt |
| Nachaktion | Post action | Vom Administrator eingetragener Schritt nach einem Auftrag: Ausgaben kopieren oder verschieben, ein Programm starten oder einen Webhook senden |
| Fehleraktion | Error action | Nachaktion eines gescheiterten Auftrags (`on_error`); wirkt auf die Eingänge im Fehlerordner |
| Auftragsprotokoll | Job log | Textdatei je Hotfolder-Auftrag mit Eingängen, Vorlage, Parametern, Aufruf, Meldungen, Ausgaben, Aktionen und Dauer; das Fehlerprotokoll ist eine Kopie davon |
| Dienstprotokoll | Service log | `service.log` des Hotfolder-Dienstes: Start, Ende, Verbindungen, Zustände der Aufträge; ohne Parameterwerte und Dateiinhalte |
| Steueradresse | Control address | Unix-Socket bzw. Named Pipe, über die App, CLI und Infobereich den Hotfolder-Dienst steuern; nur für das Dienstkonto, Administratoren und die Bedienergruppe |
| Im Programm ausführen | Run in the app | Die App führt die Hotfolder selbst aus, ohne installierten Dienst; sie enden mit der App |
| Bedienergruppe | Operators group | Lokale Windows-Gruppe „Spork Imposer Operators“, deren Mitglieder die Steueradresse des Hotfolder-Dienstes benutzen dürfen; unter Linux und macOS die Gruppe `spork-imposer` |
| Dienst-SID | Service SID | Eigene Sicherheitskennung eines Windows-Dienstes (`NT SERVICE\<Name>`); Rechte am Datenordner hängen an ihr und bleiben beim Wechsel des Anmeldekontos gültig |
| Verkettung | Chaining | Ein Hotfolder legt seine Ausgabe in den Eingangsordner eines anderen; Kreise sind verboten |
| Infobereich | Notification area | Bereich der Task- bzw. Menüleiste mit Statussymbolen; dort zeigt `spork-hotfolderd tray` den Zustand des Dienstes |
| Kostenindex | Cost index | Relative Kosten einer Layout-Variante; 100 ist die günstigste der angezeigten Varianten (U7) |
| Layout-Vorschlag | Layout suggestion | Von der Auto-Planung erzeugtes Layout für einen Teil, mit Kennzahlen, Kostenindex und Begründung (5.14) |
| Kostengrundlage | Cost basis | Geld, wenn Papier- und Pressenpreise gepflegt sind, sonst normalisierte Punkte (5.14) |
| Harte Regel | Hard rule | Bedingung, die ein Layout-Vorschlag erfüllen muss, z. B. druckbarer Bereich inklusive Marken oder Laufrichtung (5.14) |
| Basis-Layout | Base layout | Vorhandenes Layout eines Teils, dessen Marken und Einstellungen die Vorschläge übernehmen (5.14) |
| Falzschritt | Fold step | Ein Falz an einem Falzbogen-Exemplar oder gefalzten Produkt; Kennzahl der Layout-Vorschläge, die Falzkosten zählen je Falzbogen (5.14) |
| Falzmaschine | Folding machine | Maschine, die Druckbogen falzt; ihr größter Bogen und ihre höchste Bruchzahl begrenzen die Layout-Vorschläge |
| Schneidlage | Lift | Stapel Bogen, der in einem Durchgang geschnitten wird; die Bogen je Schneidlage teilen die Schnittkosten auf |
| Akzentfarbe | Accent color | Farbe für Fokus, aktive Tabs und Hauptschaltflächen; getrennt vom Thema wählbar, nie für Status (7.9) |
| Quellseite | Source page | Seite in ihrer Quelldatei, im Unterschied zur Seite im Auftrag (U4) |
| Statusfarbe | Status color | Farbe für Fehler, Warnung, Hinweis oder Erfolg; immer zusammen mit Symbol und Text (7.1 Nr. 10) |
| Ausweichpaar | Fallback pair | Ersatz für eine Statusfarbe in Dunkel und Hell, solange eine Akzentfarbe aktiv ist, die ihr zu ähnlich ist (7.9, U11) |
| Farbabstand (ΔE00) | Color difference (ΔE00) | Wahrgenommener Unterschied zweier Farben nach CIEDE2000; unter 10 wirken sie auf einen Blick ähnlich |
| Seitenrahmen | Page boxes | MediaBox, CropBox, BleedBox, TrimBox und ArtBox einer PDF-Seite (ISO 32000); fehlt einer, gilt der nächste der Kette TrimBox → CropBox → MediaBox |
| Bezugspunkt | Anchor point | Einer von neun Punkten eines Rahmens (Ecken, Kantenmitten, Mitte), an dem ein Element ausgerichtet wird |
| Standardformat | Standard size | Eingebautes Papier- oder Bogenformat (DIN A/B/C, RA/SRA, US, JIS, gängige Bögen); in Feldern als `a4.w` oder `sra3.h` nutzbar |
| Ausdruck | Expression | Rechen- oder Bedingungstext in Feldern und Marken, z. B. `210mm + 2*3mm` oder `sheet.index == 1` |
| Bereichsausdruck | Page range expression | Seitenauswahl als Text: `1-8, 13`, `gerade`, `(n-1)-n`, `1-n:4` (jede vierte); `n` ist die letzte Seite (B02) |
| Platzhaltertext | Text template | Text mit Platzhaltern für Beschriftungen, Datenfelder und Dateinamen, auch mit Bedingungen `{if …}…{end}` |
| Platzhalter | Placeholder | `{…}` in einem Platzhaltertext; wird bei der Ausgabe durch den Wert ersetzt, z. B. `{sheet.index}` |
| Formatangabe | Format specifier | Teil nach `:` in einem Platzhalter: `03` (Stellen), `.2` (Nachkommastellen), `mm` (Einheit), `%Y-%m-%d` (Datum) |
| Beschnittmarken | Bleed marks | Markieren die Außenkante des Anschnitts |
| Falzmarken | Fold marks | Markieren Falzlinien am Bogenrand |
| Mittenmarken | Centre marks | Markieren die Bogenmitte an den Kanten |
| Greifermarke | Gripper mark | Zeigt die Greiferkante des Bogens |
| Infozeile | Slug line | Textzeile auf dem Bogen mit Auftrag, Teil, Bogen und Seite |
| Bibliothek | Library | Gespeicherte Presets in drei Ebenen: Eingebaut, Team, Benutzer (4.7) |
| Team-Ordner | Team folder | Gemeinsamer Ordner einer Bibliotheksebene, den mehrere Rechner nutzen; wahlweise nur lesbar |
| Preset | Preset | Gespeicherte Vorgabe der Bibliothek: Druckmaschine, Papier, Bogenformat, Falzschema, Marke, Markensatz, Ausgabeprofil |
| Markensatz | Mark set | Marken, die zusammen angewendet werden, z. B. „Standard“ oder „Offset“ |
| Ausgabeprofil | Output profile | Gespeicherte Einstellungen für PDF-, JDF- und Schnittdaten-Ausgabe |
| Ausgabebedingung | Output intent | Druckbedingung, für die eine PDF/X-Datei angelegt ist |
| Papiervolumen | Paper bulk (volume) | Blattdicke in µm je g/m²; ergibt mit dem Flächengewicht die Blattdicke |
| Prüfmeldung | Finding (issue) | Fehler, Warnung oder Hinweis aus Prüfung oder Berechnung, mit festem Code (5.18) |
| Verlauf | History | Liste der Bearbeitungsschritte eines Auftrags; Klick springt zu einem Stand (4.9) |
| Handänderung | Manual override | Von Hand geänderter Nutzen, der bei jeder Neuberechnung erhalten bleibt |
| Sperrdatei | Lock file | Datei neben dem Auftrag, die zeigt, wer ihn geöffnet hat (4.9) |
| Neu verknüpfen | Relink | Einer Quelle eine andere Datei geben; Kennung, Seiten und Anpassungen bleiben |
| Hinweisleiste | Notice bar | Nicht modale Zeile über dem Dokument mit Meldung und Schaltflächen |
| Sperre übernehmen | Take over the lock | Die Sperrdatei eines anderen Programms ersetzen und den Auftrag beschreibbar öffnen |
| Quellanalyse | Source analysis | Einmalige Untersuchung einer Quelldatei: Seitenrahmen, Farben, Schriften, Bilder, Ebenen; gespeichert je Datei-Hash (6.2) |
| Prüfbericht der Quelle | Source preflight report | Befunde der Quellanalyse, aus denen die Quell-Prüfmeldungen entstehen (ppi, RGB, Schriften, Transparenz, Sonderfarben) |
| Effektive Auflösung | Effective resolution | Pixel eines Bildes je Zoll in der Größe, in der es auf der Seite steht (ppi) |
| Inhaltsbereich | Content area | Rechteck um alle Objekte einer Seite; zeigt, ob Inhalt in den Anschnitt reicht |
| Sonderfarbe | Spot color | Eigene Druckfarbe neben CMYK, in der PDF als `Separation` oder als Farbmittel in `DeviceN` |
| Überdrucken | Overprint | Objekt wird auf die darunterliegenden Farben gedruckt, statt sie auszusparen |
| Transparenzgruppe | Transparency group | Seite oder Objekt mit eigener Transparenz-Verrechnung (`/Group /S /Transparency`) |
| Ebene | Layer (optional content) | Ein- und ausblendbarer Inhalt einer PDF (Optional Content Group) |
| Anmerkung | Annotation | Kommentar, Formularfeld oder Stempel auf einer PDF-Seite; nur mit Druck-Flag Teil des Drucks |
| Bogenfolge | Sheet order | Reihenfolge der Bögen in der Ausgabe: aufsteigend, absteigend, Rückseiten zuerst |
| Ausgabelage | Output orientation | Lage der Ausgabeseite: wie der Bogen, Hochformat oder Querformat; der Bogen wird dafür um 90° gedreht |
| Duplex-Passerkorrektur | Duplex registration correction | Versatz, Drehung, Maßstab und Scherung der Rückseite, die den wiederholbaren Passerfehler einer Duplex-Digitaldruckmaschine ausgleichen (5.15) |
| Passer-Testbogen | Registration test sheet | Bogen mit Skalen auf der Vorderseite und Messlinien auf der Rückseite; duplex gedruckt zeigt er gegen das Licht den Passerfehler, aus dem die Engine die Duplex-Passerkorrektur berechnet (5.15) |
| Messpunkt | Measuring point | Stelle des Passer-Testbogens (A–E), an der der Bediener den Versatz der Rückseite in x und y abliest (5.15) |
| Seitenbeschriftung | Page label | Name einer Ausgabeseite, den PDF-Betrachter statt der Seitenzahl zeigen, z. B. „Bogen 1 Vorderseite“ |
| Nutzenblock | Block of pages | Rechteck um die Endformate aller Nutzen eines Bogens; wählbar als TrimBox der Ausgabe |
| Reproduzierbare Ausgabe | Reproducible output | Gleicher Auftrag und gleiche Zeitangabe ergeben bytegleiche Dateien (ADR-0016) |
| Textformung | Shaping | Umsetzung von Zeichen in Glyphen mit Kerning, Ligaturen, verbundenen Buchstaben (Arabisch) und Schreibrichtung |
| Ersatzschrift | Fallback font | Schrift für Zeichen, die der gewählten Schrift fehlen: Inter, Noto Sans Arabic, Noto Sans Hebrew, danach installierte Schriften |
| Einbettungsrecht | Embedding permission | Angabe einer Schrift (`fsType`), ob sie eingebettet und ob sie als Teilmenge eingebettet werden darf |
| Schrift-Teilmenge | Font subset | Eingebettete Schrift mit nur den benutzten Glyphen; ihr Name beginnt mit sechs Großbuchstaben und `+` |
| Schnittkontur | Cut contour | Linie, an der ein Schneidegerät schneidet; in der Ausgabe auf der Ebene „Spork – Schnitt“ (ISO 19593-1, Schritt „Cutting“) in der Sonderfarbe `CutContour` |
| QR-Orakel | QR oracle | Automatischer Test: Jede Testseite trägt einen QR-Code mit Dokument und Seite; die gerenderte Ausgabe zeigt, ob jede Seite an der richtigen Stelle in der richtigen Drehung steht |
| Suchmuster | Finder pattern | Eines der drei Quadrate in den Ecken eines QR-Codes (oben links, oben rechts, unten links); ihre Lage zeigt die Drehung des Codes |
| Ruhezone | Quiet zone | Heller Rand um einen Barcode oder QR-Code, den Lesegeräte brauchen |
| Render-Vergleich | Render diff | Test, der eine gerenderte Seite mit einem gespeicherten Referenzbild vergleicht und nur Abweichungen über einer Toleranz meldet |
| Seitenpool | Page pool | Alle logischen Seiten des Auftrags in ihrer Reihenfolge, unabhängig davon, auf welchem Layout sie stehen |
| Seitenzuordnung | Page assignment | Regeln je Layout, welche Seiten des Pools in welcher Reihenfolge auf seine Nutzen kommen |
| Rückenbreite | Spine width | Breite des Buchrückens; fest eingegeben oder automatisch aus Blattzahl und Papierdicke berechnet |
| Klappen | Flaps | Nach innen gefalzte Verlängerungen eines Umschlags an Vorder- und Rückseite |
| Lochrand | Hole margin | Abstand der Stanzlöcher von der Bindekante bei Spiral- und Wire-O-Bindung |
| Ersatzauflösung | Fallback resolution | Auflösung in dpi für ein Bild, das selbst keine nennt; beim Hinzufügen der Quelle festgelegt, Standard 300 dpi |
| Bogenleiste | Sheet strip | Leiste mit kleinen Vorschaubildern aller Bögen des Auftrags zum Blättern und Springen |
| Schnellstart | Quick start | Panel, das in wenigen Schritten von der PDF-Datei über Produkt und Vorschlag zum Export führt |
| Ablagefläche | Drop area | Fläche, auf die der Benutzer Dateien zieht, um sie zu öffnen oder hinzuzufügen |
| Verdeckt (Asset) | Hidden (asset) | Ein Asset, dessen ID eine höhere Bibliotheksebene ebenfalls hat; wirksam ist das der höheren Ebene |
| Planobogen | Flat sheet | Ungefalzter Bogen mit der Lage aller Seiten, wie sie das Falzschema vorgibt; auch der Teil eines Produkts, der ungefalzt bleibt |
| Bibliotheksmarke | Library mark | Marke, die auf eine Markendefinition der Bibliothek verweist; Änderungen im Auftrag stehen als Abweichung darüber |
| Inline-Marke | Inline mark | Marke, deren ganze Definition im Auftrag steht, ohne Verweis auf die Bibliothek |
| Auftragskopie | Job copy | Kopie eines Presets der Bibliothek, die im Auftrag liegt und dort geändert wird; das Preset der Bibliothek bleibt unverändert |
| Lage zum Inhalt | Stacking | Ob eine Marke über oder unter den platzierten Seiten liegt |
| Datensatz-Navigator | Record navigator | Bedienelement „Datensatz n von N“ zum Blättern durch die Datensätze und Springen zu ihrem Nutzen |
| Feldstatistik | Field statistics | Je Feld der Datenquelle kürzeste und längste Länge sowie die Zahl leerer und ungültiger Werte |
| Kalibrier-Assistent | Calibration assistant | Geführter Ablauf der Duplex-Passerkorrektur: Testbogen drucken, Abweichungen messen, Korrektur berechnen |
| Restabweichung | Residual | Abweichung, die nach der berechneten Passerkorrektur zwischen Vorder- und Rückseite bleibt |
| Nullpunkt-Blatt | Zero leaf | Blatt einer Sammeleinheit, dessen Seiten der Bundzuwachs nicht verschiebt; die anderen werden relativ dazu verschoben |
| Exportrevision | Export revision | Stand des Auftrags, aus dem ein Export erzeugt wird; spätere Änderungen fließen nicht mehr ein |
| Dateiliste | File list | Vorschau der Dateien, die ein Export schreiben wird, mit Namen, Inhalt und Bögen |
| Schnittbild | Cut diagram | Zeichnung eines Bogens mit den nummerierten Schnitten in ihrer Reihenfolge |
| Schlüsselbund | Key store | Der Speicher des Betriebssystems für Kennwörter; dort kann Spork Imposer das Passwort einer geschützten Quelle ablegen, im Auftrag steht nur der Verweis |
| Geschützte Quelle | Protected source | PDF-Datei, die sich nur mit einem Passwort öffnen lässt; das Passwort gilt für die Sitzung oder liegt im Schlüsselbund, nie im Auftrag |
| Update-Prüfung | Update check | Abfrage, ob es eine neuere Version gibt; nur eingeschaltet oder auf Wunsch, lädt und installiert nichts selbst |
| Update-Manifest | Update manifest | Kleine, signierte Datei eines Release mit Version, Kanal und Adressen; die Update-Prüfung liest nur sie |
| Update-Kanal | Update channel | „Stabil“ oder „Beta“: welche Versionen die Update-Prüfung meldet |
| Installationsprogramm | Installer | Paket, das Spork Imposer auf einem System einrichtet und wieder entfernt (NSIS, MSI, DMG, deb, rpm, AppImage) |
| Software-Stückliste | Software bill of materials (SBOM) | Maschinenlesbare Liste aller Bestandteile eines Programms mit Versionen und Lizenzen |
