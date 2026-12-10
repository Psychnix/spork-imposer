# UI-Specs – Übersicht und gemeinsame Regeln

> M6b, geschrieben von Opus. Grundlage: Plan 7 und 07b, 3.3–3.5, 4.9; Specs `session-rpc.md` und `canvas.md` (Canvas-Kern). Diese Specs sind der Auftrag für Block B (M7–M13, Sonnet). Was hier nicht steht, entscheidet Sonnet nicht allein: Fehlt etwas, kommt es als Anforderung nach `docs/specs/engine-backlog.md` (Engine) oder als offene Frage nach `docs/STATUS.md`.

## 1. Dateien
| Datei | Inhalt | Meilenstein |
|---|---|---|
| [`commands.md`](commands.md) | Befehlsregistry: jeder Menübefehl (7.7), jedes Werkzeug, jede Ansicht mit ID, Kürzel, Verfügbarkeit und Session-Aufruf; Lücken der Session-Schnittstelle | M7 (Registry), alle |
| [`shell.md`](shell.md) | Fenster, Titelleiste, Dokument-Tabs, Arbeitsbereiche, Docks, Werkzeugleiste, Werkzeugoptionen, Statusleiste, Befehlspalette, Keymaps, Aufgaben-Center, Toasts, Einstellungsseite, Fokusmodus, zweites Fenster, Designsystem und Feldkomponenten | M7 |
| [`canvas.md`](canvas.md) | Canvas der App auf dem Canvas-Kern: Ansichtsmodi, Kachel-Pipeline, Einblendungen, Werkzeuge, Inline-Maße, Hover-Karte, Kontextmenüs, Mini-Navigator | M8 |
| [`panels-core.md`](panels-core.md) | Quellen, Seiten, Bogenleiste, Inspector (alle Kontexte), Struktur, Prüfungen, Verlauf, Bibliothek, Schnellstart, Layout-Vorschläge; Arbeitsbereiche Start, Seiten, Ausschießen | M9 |
| [`panels-domain.md`](panels-domain.md) | Marken-Liste und Marken-Editor, Variable Daten, Falzschema-Editor, 3D-Falzvorschau, Signaturplan, Bundzuwachs, Sammelform, Kacheln, Schnittplan, Ausgabe, Statistik & Kosten, Passer-Kalibrierung, Separationen (Platzhalter); Arbeitsbereiche Marken, Falzen, Ausgabe | M10 |
| [`files.md`](files.md) | Speichern, Laden, Autosave, Wiederherstellung, Sperrdatei, Verknüpfungen, `.sporkpack`, Bibliotheksverwaltung, Einstellungen sichern, Erst-Start, Tour, Beispielaufträge, Hilfe, Diagnosepaket, Fehleranzeige, Dateizuordnung, Einzelinstanz, Cache und Datenschutz | M11 |
| [`../hotfolder.md`](../hotfolder.md) | Hotfolder-Dienst und Arbeitsbereich Automatisierung | M12 |
| [`../canvas.md`](../canvas.md) | Canvas-Kern `spork-canvas` (fertig in M6b) | M6b |
| [`../session-rpc.md`](../session-rpc.md) | Session-Schnittstelle | M6b |

## 2. Aufbau jeder Panel-Spec
Jedes Panel hat dieselben Unterabschnitte, in dieser Reihenfolge:
1. **Zweck** – ein Satz.
2. **Daten** – welche Ausschnitte (`get_slice`), Ansichtszustand und Einstellungen es liest, und nach welchem Ereignis es sie neu holt.
3. **Aufbau** – Bereiche, Spalten, Felder von oben nach unten; bei Feldern der Eigenschaftspfad (`EntityPath` + JSON-Pointer).
4. **Aktionen** – je Aktion der Befehl aus `commands.md` oder der Session-Aufruf, mit Verlaufstext.
5. **Zustände** – leer, lädt, veraltet, Fehler, schreibgeschützt; was jeweils zu sehen ist.
6. **Tastatur** – Kürzel im Panel, Fokusreihenfolge.
7. **Barrierefreiheit** – Rollen und Namen im Bedienhilfen-Baum.
8. **Abnahmetests** – nummeriert, mit MockSession-Aufnahme (`fixtures/mock-session/<name>.json`) oder echter Session.

## 3. Gemeinsame Regeln
### 3.1 Daten
- **Nur über die Session.** Ein Panel liest Daten nur aus Ausschnitten, dem Ansichtszustand und den Einstellungen (`session-rpc.md` Abschnitt 1 Nr. 6). Ausnahmen: Dateidialoge des Systems, „In Ordner zeigen“, „In Standard-Anwendung öffnen“ und der Kachel-Dienst der App (`canvas.md` Abschnitt 3).
- **Neu holen:** Nach `job_changed` holt ein Panel die Ausschnitte neu, für die `Changes::affects` wahr ist. Ausschnitte der Engine (`imposed`, `sheet`, `stats`, `signature_plan`, `cut_plans`, `gang_plans`, `issues`) erst nach `imposed_changed`. Eine Antwort mit kleinerer Revision als die höchste gesehene wird verworfen.
- **Gemeinsamer Speicher:** Die App hält je Dokument einen `SliceStore` (`app/src/session/store.rs`): Ausschnitt → (Revision, Daten, Zustand). Panels lesen aus ihm und melden, welche Ausschnitte sie sichtbar brauchen; der Store fordert jeden Ausschnitt nur einmal an, auch wenn ihn mehrere Panels zeigen.
- **Große Listen** fordern nur den sichtbaren Bereich plus eine Seite Vorlauf an (`pages`, `records`: höchstens 1.000 Einträge je Anfrage).

### 3.2 Zustände
| Zustand | Wann | Anzeige |
|---|---|---|
| **leer** | Ausschnitt da, aber ohne Einträge | Leerer Zustand mit Satz und Hauptaktion (z. B. „Noch keine Quellen. PDF hier ablegen oder Quellen hinzufügen.“, Schaltfläche) – 7.10 |
| **lädt** | erste Anfrage läuft | Gerüst in der endgültigen Form (graue Zeilen), kein Drehkreis unter 300 ms |
| **veraltet** | neuer Stand angefordert, alter wird gezeigt | alter Inhalt bleibt; nach 300 ms der Hinweis „Vorschau wird aktualisiert“ (Text `ui-refreshing`) oben im Panel (U9) |
| **Fehler** | Anfrage scheitert | Text `session-error-<code>` im Panel, technische Meldung aufklappbar, Schaltfläche „Erneut versuchen“ |
| **kein Dokument** | kein Auftrag offen | Panel zeigt „Kein Auftrag geöffnet“ und die Aktionen Neu, Öffnen |
| **schreibgeschützt** | Dokument mit `read_only` geöffnet | alle Felder lesbar, nicht editierbar; Hinweisleiste „Schreibgeschützt geöffnet“ |

### 3.3 Änderungen am Auftrag
- **Ein Bedienschritt, ein Verlaufsschritt.** Eine Aktion mit mehreren Befehlen sendet `begin_tx` mit Verlaufstext, die Befehle als `dispatch`, dann `commit_tx`. Eine Aktion mit genau einem Befehl sendet nur `dispatch`. Ausnahme: Nennt eine Panel-Spec für eine Aktion mit einem Befehl einen eigenen Verlaufstext, sendet die App `begin_tx` mit diesem Text, den Befehl und `commit_tx`.
- **Revision:** Felder und Aktionen setzen `if_revision` auf die Revision des Ausschnitts, aus dem sie angezeigt wurden (bei Transaktionen im `begin_tx`). Bei `stale`: Feld zeigt den neuen Wert, Eingabe bleibt als Entwurf stehen, Hinweis „Der Auftrag hat sich geändert. Eingabe erneut bestätigen.“ (`ui-stale-input`).
- **Werte, die Ziehen erzeugt** (Zahlenfeld am Label ziehen, Schieberegler), laufen wie Gesten: `begin_tx` beim Start, `dispatch` mit absoluten Werten, `commit_tx` beim Loslassen, `cancel_tx` bei `Esc`.
- **Neue IDs** erzeugt die App als UUID v7 (`uuid`-Crate). Die Session prüft Eindeutigkeit (`duplicate`).
- **Neue Verlaufstexte** stehen in `resources/i18n/<lang>/session.ftl` und in `LABEL_KEYS` (`crates/spork-session/src/command.rs`); der Test `every_label_and_error_has_a_text` prüft sie.

### 3.4 Texte
- Alle sichtbaren Texte über Fluent (`spork-i18n`). Neue Dateien: `commands.ftl` (Befehle), `ui.ftl` (Shell, gemeinsame Texte), `panels.ftl` (Panels), `inspector.ftl` (Felder). Schlüssel nach Bereich: `cmd-…`, `ui-…` (Fehlertexte der App `ui-error-<name>`), `panel-<id>-…` (`PanelId` aus `shell.md` 3.2 unverändert, auch mit `_`, z. B. `panel-fold_editor-…`), `field-<entity>-<pointer>` (Pointer mit `-` statt `/`, z. B. `field-layout-generator-cell-spine`).
- Gemeinsamer Text für Stellen, deren Anfrage noch fehlt (Lücken in `commands.md` 14, `panels-core.md` 1.3, `panels-domain.md` 1.4, `../engine-backlog.md`): Tooltip `ui-not-available` („In dieser Version noch nicht verfügbar“ / „Not available in this version yet“). Die Stelle ist ausgegraut, bleibt aber fokussierbar, damit der Bildschirmleser den Text liest.
- UI-Begriffe nach dem Glossar (12.3). Ein neuer Fachbegriff kommt zuerst ins Glossar.
- Zahlen, Maße und Daten nach Sprache formatiert (7.1 Nr. 16); Maße in der Einheit aus `settings.units`, bei `mm` mit einer Nachkommastelle, `cm` zwei, `in` drei, `pt` einer.

### 3.5 Barrierefreiheit (für alle Panels)
- Jedes Bedienelement hat Rolle und Namen; Symbolschaltflächen haben den Befehlstitel als Namen und Tooltip.
- Zielgröße mindestens 24 × 24 px auch bei 80 % Skalierung; sichtbarer Fokus, der beim Scrollen nicht verdeckt wird.
- Zu jedem Ziehen gibt es einen Weg ohne Ziehen (Menübefehl, Zahlenfeld, „Verschieben nach …“).
- Status immer mit Symbol und Text (7.1 Nr. 10).
- Tests lesen den Bedienhilfen-Baum über `egui_kittest` (AccessKit).

### 3.6 Tests
- **Panel-Tests** laufen mit `MockSession` gegen Aufnahmen aus `fixtures/mock-session/` (Liste: `fixtures/mock-session/README.md`), ohne Engine und Worker. Eine Aufnahme gehört zu einem Referenzauftrag; jede Panel-Spec nennt die Aufnahmen ihrer Tests.
- **Ende-zu-Ende-Tests** mit echter Session und Workern nur dort, wo die Spec es sagt (Export, Analyse).
- **Bild-Snapshots** je Panel in Dunkel und Hell, Deutsch, bei 100 %; zusätzlich je Arbeitsbereich in Englisch. Neue Snapshots nur mit `SPORK_SNAPSHOTS=update`.
- Ein Test, der einen Auftrag ändert, prüft die gesendeten Anfragen (Befehl, Pointer, Wert, `if_revision`, Verlaufstext), nicht nur das Bild.

## 4. Vollständigkeits-Checkliste (Abnahme M6b)
Jeder Punkt verweist auf die Stelle, die ihn spezifiziert.

### 4.1 Panels (7.4)
| Panel | Spec |
|---|---|
| Quellen | `panels-core.md` 2 |
| Seiten | `panels-core.md` 3 |
| Bogenleiste | `panels-core.md` 4 |
| Inspector | `panels-core.md` 5 |
| Struktur | `panels-core.md` 6 |
| Bibliothek | `panels-core.md` 7 |
| Prüfungen | `panels-core.md` 8 |
| Verlauf | `panels-core.md` 9 |
| Layout-Vorschläge | `panels-core.md` 10 |
| Schnellstart (7.8) | `panels-core.md` 11 |
| Marken-Liste | `panels-domain.md` 2 |
| Variable Daten | `panels-domain.md` 3 |
| Falzschema-Editor | `panels-domain.md` 4 |
| 3D-Falzvorschau | `panels-domain.md` 5 |
| Signaturplan-Tabelle | `panels-domain.md` 6 |
| Bundzuwachs-Tabelle | `panels-domain.md` 7 |
| Sammelform | `panels-domain.md` 8 |
| Kacheln | `panels-domain.md` 9 |
| Schnittplan | `panels-domain.md` 10 |
| Ausgabe (Ausgabeprofil, Datenexporte, Ausgabevorschau) | `panels-domain.md` 11 |
| Statistik & Kosten | `panels-domain.md` 12 |
| Duplex-Passerkorrektur (Kalibrier-Assistent) | `panels-domain.md` 13 |
| Separationen (optional) | `panels-domain.md` 14 (Platzhalter bis M14) |
| Aufgaben | `shell.md` 9 |
| Hotfolder, Regel-Editor, Warteschlange, Protokoll, CLI-Befehlsgenerator | `../hotfolder.md` (Arbeitsbereich Automatisierung) |
| Canvas | `canvas.md` |

### 4.2 Arbeitsbereiche (7.3)
| Arbeitsbereich | Spec |
|---|---|
| Start | `panels-core.md` 12.1 |
| Seiten | `panels-core.md` 12.2 |
| Ausschießen | `panels-core.md` 12.3 |
| Marken | `panels-domain.md` 15.1 |
| Falzen | `panels-domain.md` 15.2 |
| Ausgabe | `panels-domain.md` 15.3 |
| Automatisierung | `../hotfolder.md` |
| Dock-Regeln, Speichern, Zurücksetzen | `shell.md` 4 |

### 4.3 Menübefehle (7.7)
Jeder Eintrag der Menüs Datei, Bearbeiten, Auftrag, Seiten, Bogen, Marken, Ansicht, Fenster, Automatisierung und Hilfe steht mit Session-Aufruf in `commands.md` Abschnitte 3–12. Der Test `every_menu_entry_is_registered` (M7) vergleicht die Menüs mit der Registry.

### 4.4 Gesten (7.5)
Alle Gesten mit Befehl und Transaktion stehen in `../canvas.md` Abschnitt 8; ihre Umsetzung in der App (Zeichnen, Vorschau, Kontextmenüs) in `canvas.md`.

### 4.5 Querschnitt
| Thema | Spec |
|---|---|
| Feldkomponenten (7.6) | `shell.md` 12 |
| Herkunftssymbole (7.1 Nr. 5, U3) | `panels-core.md` 5.2 |
| Befehlspalette (U8) | `shell.md` 7 |
| Ausgabestand und „Vorschau wird aktualisiert“ (U9) | Abschnitt 3.2, `panels-domain.md` 11 |
| Erst-Start, Tour, Hilfe (7.10) | `files.md` |
| UX-Audit-Prüfpunkte (7.11) | Abnahmetests der einzelnen Specs |
