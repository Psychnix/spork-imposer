# Prüfliste Spike-Programme (M1)

Diese Liste ist für Projektinhaber (Windows 10) und Mac-Tester. Das Toolkit ist gewählt: egui (ADR-0013, Abnahmepunkt 1). Geprüft werden das Spike-Programm `spike-egui` und der Design-Prototyp `spork-prototype`. Die Ergebnisse der Schritte 9–18 (Tastatur, Bildschirmleser, Texteingabe) fließen in die Shell-Spec in M6b. Die Werte aus der CI stammen von Rechnern ohne Grafikkarte und gelten nur als Untergrenze. Deshalb zählen hier die Werte von echten Rechnern.

## Vorbereitung
1. Aus dem CI-Lauf des Pull-Requests (Seite „Checks“ → „CI“ → „Summary“ → „Artifacts“) das Paket für dein System laden (`spike-windows-x64`; `spike-macos-arm64` für Macs mit Apple-Chip M1 bis M4, `spike-macos-x64` für Intel-Macs; `spike-linux-x64`) und entpacken. Unter macOS und Linux steckt darin eine `.tar.gz`-Datei, die du noch einmal entpackst (Doppelklick oder `tar -xzf spike-….tar.gz`); nur so bleiben die Programme ausführbar. Im Ordner liegen die Kommandozeile `spork`, der Viewer `spork-app`, das Spike-Programm `spike-egui`, der Design-Prototyp `spork-prototype`, der Render-Worker, PDFium, `book-1024.pdf`, `README.txt` (was welches Programm kann) und unter `lizenzen/` die Lizenztexte. Die Pakete stehen 30 Tage zum Download bereit.
   **Linux, einfacher:** Das Artefakt `spike-linux-x64-appimage` laden und entpacken. Darin liegt `Spork-Imposer-Test-<Commit>-x86_64.AppImage`. Einmal ausführbar machen (`chmod +x Spork-Imposer-Test-*.AppImage` oder im Dateimanager unter „Eigenschaften“), dann starten. Ohne Argument (auch per Doppelklick) startet der Design-Prototyp; `./Spork-Imposer-Test-*.AppImage spike-egui` startet das Spike-Programm, `… spork-app` den Viewer und `… spork --help` die Kommandozeile. Meldet das AppImage, dass FUSE fehlt, `--appimage-extract-and-run` vor den Programmnamen setzen. Die Prüfliste und die Lizenztexte stecken im AppImage unter `usr/share/doc/spork-imposer/`. Welche glibc das System mindestens braucht, steht in der CI-Zusammenfassung unter „Systemvoraussetzungen linux-x64“.
2. **Windows:** Die Programme sind nicht signiert. SmartScreen warnt; „Weitere Informationen“ → „Trotzdem ausführen“.
3. **macOS:** Nicht signiert. Einmal im Terminal im entpackten Ordner `xattr -dr com.apple.quarantine .` ausführen, dann per Doppelklick oder `./spike-egui` starten. Die Programme brauchen macOS 13 oder neuer.

## Ablauf `spike-egui`
| Nr. | Schritt | Erwartung | Notieren |
|---|---|---|---|
| 1 | Programm starten | Drei Panels „Seiten“, „Bogen“, „Inspector“; der Bogen füllt sich mit 64 Vorschaubildern | „Erstes Vorschaubild“ und „Alle Vorschaubilder“ aus dem Inspector |
| 2 | `F9` (Messung, 5 s Pan und Zoom), Fenster normal groß | Bogen fährt und zoomt flüssig | Zeile „Pan/Zoom“ (fps, Median, 95 %) |
| 3 | Fenster maximieren, `F9` erneut | wie 2 | Zeile „Pan/Zoom“ |
| 4 | Mausrad, Ziehen, `Strg+0`, `Strg+1` | Zoom zur Maus, Verschieben, Einpassen, 100 % | Ruckeln? Verzögerung? |
| 5 | `Strg+K` (macOS `⌘K`), „zweites“ tippen, Enter | Zweites Fenster „Bogen (Fenster 2)“ öffnet sich | – |
| 6 | Zweites Fenster auf den zweiten Monitor ziehen (falls vorhanden); in einem Fenster einen Nutzen anklicken | Auswahl erscheint sofort in beiden Fenstern | Verzögerung? Fehler? |
| 7 | Im Inspector „Bundsteg“ auf `10 mm + 2 cm` setzen, Enter | Feld zeigt „30 mm“, beide Bögen ändern die Abstände | – |
| 8 | „Bundsteg“ auf `2 furlong`, Enter | Meldung mit ⚠ unter dem Feld, Wert bleibt 30 mm | – |
| 9 | Nur mit Tastatur: `Tab` durch alle Bedienelemente | Jedes Element erreichbar, Fokus sichtbar | Was nicht erreichbar ist |
| 10 | Thema umschalten, UI-Skalierung 150 % und 200 % (Befehlspalette: „Skalierung“) | Alles wird größer und bleibt scharf; beide Fenster folgen | Abgeschnittenes, Unschärfe |
| 11 | Systemskalierung ändern (Windows: Anzeige 150 %/200 %; Mac: Retina-Monitor oder „Skaliert“) und neu starten | Text scharf, Layout ordentlich | Auffälligkeiten |

## Bildschirmleser
- **Windows:** Sprachausgabe mit `Strg+Win+Enter`; falls vorhanden zusätzlich NVDA.
- **macOS:** VoiceOver mit `⌘F5`.
- **Linux:** Orca.

| Nr. | Schritt | Erwartung |
|---|---|---|
| 12 | Mit `Tab` und den Lesetasten durch das Fenster | Panel-Titel „Seiten“, „Bogen“, „Inspector“ werden vorgelesen |
| 13 | Fokus ins Feld „Bundsteg“ | Vorgelesen wird „Bundsteg“ und der Wert, z. B. „30 mm“ |
| 14 | Fehler aus Schritt 8 erzeugen | Die Meldung wird vorgelesen oder ist mit dem Feld erreichbar |
| 15 | Liste „Seiten“ mit Pfeiltasten | Einträge „Nutzen n – Seite n“ werden vorgelesen; die Auswahl folgt im Bogen |

## Texteingabe
Im Suchfeld der Befehlspalette und im Feld „Bundsteg“:

| Nr. | Schritt | Erwartung |
|---|---|---|
| 16 | Tote Tasten (deutsche Tastatur): `´` dann `e`, `^` dann `a`, `^` dann Leertaste | „é“, „â“, „^“ |
| 17 | Eingabemethode (IME), z. B. Japanisch: `nihon` → Umwandeln → Bestätigen | Vorschlagstext erscheint am Cursor; nach Bestätigen steht „日本“ im Feld |
| 18 | Kopieren/Einfügen (`Strg+C`/`Strg+V`, macOS `⌘C`/`⌘V`) | funktioniert |

## Design-Prototyp
`spork-prototype` ist ein Klick-Dummy mit Beispieldaten und ohne Funktion dahinter (Spec: `docs/specs/design-prototyp.md`). Er zeigt, wie die Oberfläche aussehen und sich bedienen soll.

| Nr. | Schritt | Worauf achten |
|---|---|---|
| 19 | Arbeitsbereiche „Start“, „Seiten“, „Ausschießen“, „Ausgabe“ durchklicken, Thema über die Befehlspalette („Thema“) wechseln | Aufteilung, Lesbarkeit, Farben, Abstände |
| 20 | In „Ausschießen“ einen Nutzen anklicken; dann im Inspector unter „Bogen“ den „Bundsteg“ auf `10mm + 2pt` setzen | Verständlichkeit der Herkunftssymbole (Maus darüber halten), Rückgängig mit `Strg+Z` (macOS `⌘Z`) |
| 21 | Maßkette auf dem Bogen doppelklicken und einen Wert eingeben | Bedienung direkt auf dem Bogen |
| 22 | `Strg+K`, „Bundsteg“ | Sprung in den Inspector |
| 23 | `F6` und `Umschalt+F6` | Fokus wandert durch die Bereiche |

Hier zählt dein Eindruck: Was ist unklar, was fehlt, was würdest du anders anordnen? Das fließt in Kap. 07, bevor in M6b die Specs entstehen.

## Ergebnis zurückmelden
Bitte je System kurz zurückmelden: die Messzeilen aus Schritt 1–3 (oder ein Bildschirmfoto des Inspectors), dazu jede Abweichung aus den Schritten 4–18 mit Nummer. Das System bitte mit Version und Grafikkarte angeben, z. B. „Windows 10 22H2, Intel UHD 620, 2 Monitore 100 %/150 %“.
