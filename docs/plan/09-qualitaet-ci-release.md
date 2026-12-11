# 09 – Qualität, Tests, CI/CD, Release

> Modell: Test-Strategie & Orakel **Opus** (M1–M6b), Test-Boilerplate/CI/Packaging **Sonnet**, Audit **Opus** (M14).

## 9.1 Testpyramide
| Ebene | Werkzeug | Inhalt |
|---|---|---|
| Unit (Rust) | `cargo nextest` | Geometrie, Parser, Einheiten, Ausdrücke, Migrationen, jeder Generator |
| Property (Rust) | `proptest` | Invarianten (s. 9.2) über zufällige Jobs |
| Snapshot (Rust) | `insta` | `ImposedJob`-JSON für ~80 Referenzjobs (Golden-Dateien, Review bei Änderung) |
| PDF-Struktur | `qpdf --check` + eigene Assertions | Boxen, OCGs, OutputIntent, Schriften, keine Rekompression, PDF/X-Pflichten |
| PDF-Render-Diff | PDFium-Render → PNG → Vergleich mit Baseline (Toleranz, SSIM) | Sichtbare Regressionen |
| **QR-Orakel** | Fixture-Seiten mit QR (Doku/Seite/Orientierung) → Render → `rxing`-Decode je Nutzen | Richtige Seite an richtiger Stelle in richtiger Drehung – vollautomatisch |
| Fuzzing | `cargo-fuzz` | PDF-Analyse, Job-JSON, Ausdrucksparser, Sidecar-Dateien |
| Benchmarks | `criterion` + Budgets | Engine, Analyse, Export, Render |
| UI-Unit | `cargo nextest` | Feldlogik, Befehlsregistry, Keymaps, UI-Zustand, Canvas-Kern (`spork-canvas`) |
| UI-Visuell | Testschnittstelle des Toolkits (headless) + MockSession + Komponenten-Galerie | Bild-Snapshots jedes Panels/Arbeitsbereichs in Dunkel/Hell, DE/EN, auf allen drei Systemen |
| Barrierefreiheit | Abfragen über den AccessKit-Baum; Kontrastprüfung der Design-Tokens; Screenreader-Durchgang je Release (Narrator/NVDA, VoiceOver, Orca) | Rollen, Namen, Fokusreihenfolge je Arbeitsbereich; Kontraste |
| E2E | Testschnittstelle des Toolkits mit echter Session und echten Workern auf allen drei Systemen (in M1 erproben). Rückfall: Kernfluss über die CLI + manuelle Checkliste je System | Kernfluss: PDF öffnen → Vorschlag → Export |
| Gegenprobe Renderer | `mutool draw` und Ghostscript, nur als externe Testwerkzeuge im Nightly | Ausgabe-PDFs müssen auch dort fehlerfrei rendern (kein blinder Fleck durch PDFium) |
| Dauerlauf | Hotfolder 2 h im Nightly | kein Speicher- oder Handle-Leck |
| Plattform-Matrix | Windows-, macOS-, Linux-CI | Unicode-, lange und UNC-Pfade; ersetzbare Quelldateien bei offenem Auftrag (Windows) |
| CLI | `assert_cmd` + Golden | Alle Subkommandos, Exit-Codes, `--json` |

## 9.2 Invarianten (Property-Tests, Auszug)
1. Jede logische Seite erscheint genau so oft wie gefordert (1× bzw. Kopien je Seite; bei zyklisch aufgefülltem letztem Bogen zusätzlich die Füllkopien), keine fehlt (außer bewusst ausgeschlossen).
2. Vorder-/Rückseiten-Passer: Für jeden Nutzen deckt sich der Rückseiten-Trim nach Wende-Transformation mit dem Vorderseiten-Trim (alle WorkStyles).
3. Kein Nutzen außerhalb des Bogens; keine Überlappung von Trim-Rechtecken (außer in der Freien Montage, mit Warnung).
4. Falzsimulation = JDF-Katalog für alle Katalogeinträge; Recto/Verso-Paare konsistent.
5. Schneiden & Stapeln: Stapel in Slot-Reihenfolge ergeben 1..N fortlaufend.
6. CTM bildet Quell-Trim exakt auf Slot-Trim ab (±1e-6 pt).
7. Determinismus: zweimal `impose` → identischer Hash; Export im reproduzierbaren Modus bitidentisch; Golden-Hashes gleich auf Windows, macOS (ARM) und Linux.
8. Undo/Redo: beliebige Befehlsfolge + vollständiges Undo = Ausgangszustand.
9. Migration: jede alte Fixture-Version lädt in die aktuelle ohne Verlust.
10. Anschnitt bleibt erhalten: Der Anschnittrahmen jeder Fixture-Seite ist in der Ausgabe sichtbar (schützt vor dem BBox-Fehler aus 6.4).
11. Lagen, Doppelnutzen, beide Arten der Kopfbindung (Umklappen, Wenden) und der Reihenmodus von Schneiden & Stapeln bestehen das QR-Orakel.

## 9.3 Testdaten
- `cargo xtask gen-fixtures` erzeugt synthetische PDFs (keine Lizenzprobleme): Formate A3–A7/US/Visitenkarte, mit/ohne Trim/Bleed, Rotate 0/90/180/270, UserUnit, gemischte Formate, Sonderfarben (Separation/DeviceN), Transparenz, CMYK-Bilder, OCGs, Annotationen, verschlüsselt, defekte XRef, 1.024/5.000 Seiten; Nightly: 2-GB-Datei.
- Jede Fixture-Seite: große Seitenzahl, Kopfpfeil, farbiger Anschnittrahmen (Anschnitt sichtbar prüfbar), QR-Code.
- Kleiner realer Korpus (nur Dateien mit klarer Lizenz, Liste in `fixtures/CORPUS.md`).

## 9.4 Performance-Budgets (CI schlägt bei > 20 % Regression fehl)
| Szenario | Budget |
|---|---|
| `impose` 1.024 S. Buch (64 Bögen à 16 S.) | < 50 ms |
| Inkrementelle Neuberechnung 1 Layout | < 10 ms |
| PDF öffnen + Strukturanalyse 1.024 S. | < 2 s |
| Erstes Thumbnail sichtbar | < 300 ms |
| Canvas Pan/Zoom 64 Nutzen | 60 fps (≤ 16 ms/Frame) |
| Export 1.024 S. / 2 GB Quellen | < 60 s, RAM < 1,5 GB |
| App-Kaltstart | < 2 s |

## 9.5 CI (GitHub Actions)
- `ci.yml` (jede PR): rustfmt, clippy `-D warnings` (+ ausgewählte pedantic), nextest, insta-check, `cargo deny` (Lizenzen + Advisories), UI-Snapshots (Win/macOS/Linux), Build-Check Win/macOS/Linux, Schema-Aktualität. Das Testpaket baut nicht `ci.yml`, sondern `package.yml` (siehe „Kontingent schonen“).
- **Abhängigkeitsregel:** Die Crates der App und des Dienstes dürfen `spork-qpdf` auch indirekt nicht linken (ADR-014). Die CI prüft das mit `cargo tree`.
- **Alle drei Systeme bei jedem PR:** Das Repo ist öffentlich; Standard-Runner sind dafür kostenlos (Stand Dezember 2026 laut GitHub-Doku). `ci.yml` läuft deshalb bei jedem PR als Matrix auf Linux, Windows und macOS. Größere oder GPU-Runner sind kostenpflichtig und nicht vorgesehen.
- **Grenzen der Runner:** keine echte Grafikkarte (Bildraten und Zeit bis zum ersten Bild gelten nur als Untergrenze; echte Messungen auf Rechnern des Projektinhabers, M1), Windows-Runner sind Windows Server (Windows 10 testet der Projektinhaber), macOS-Runner sind Apple-Silicon-Macs (Gatekeeper, Signierung und Installation prüft der Mac-Tester). Linux läuft zusätzlich in der Cloud-Umgebung.
- **CachyOS (festgelegt 2026-12-07):** Neben Ubuntu läuft bei jedem PR ein Testjob im Container `cachyos/cachyos-v3`. Er baut den Workspace mit den neuesten Compilern und Bibliotheken der rollenden Distribution, führt alle Tests aus und liefert die Spike-PDFs für den Byte-Vergleich (ADR-016). Bildsnapshots warnen dort nur, weil ihre Referenz von Ubuntus Mesa stammt. Ubuntu bleibt Referenz und Bausystem für Linux: Ein auf CachyOS gebautes Programm verlangte dessen neueste glibc und liefe auf älteren Systemen nicht (1.5).
- **Test-AppImage (festgelegt 2026-12-07, Wunsch des Projektinhabers):** Arbeitsschritt: Linux-Tester probieren den Stand eines PR aus. Eingabe: das Testpaket aus dem Job „spike“ (linux-x64). Ergebnis: Jeder Lauf von `package.yml` lädt zusätzlich ein AppImage als Artefakt hoch, das nach `chmod +x` ohne Entpacken startet. Abnahmetest: Die CI startet `spike-egui` aus dem fertigen AppImage und verlangt dessen Messzeile. Werkzeug und Laufzeit (`appimagetool`, `type2-runtime`, beide MIT) sind auf Version und SHA-256 festgelegt; die Lizenztexte der Laufzeit und ihrer statisch gelinkten Teile liegen im AppImage. Dateien in `packaging/linux/`; `release.yml` (M13) baut darauf auf.
- **Kommandozeile und Viewer im Testpaket (festgelegt 2026-12-10, Wunsch des Projektinhabers):** Arbeitsschritt: Tester probieren den echten Funktionsumfang eines PR aus, nicht nur den Design-Prototyp. Eingabe: das Testpaket aus dem Job „spike“ auf allen vier Zielen und das Test-AppImage. Ergebnis: Das Paket enthält zusätzlich die Kommandozeile `spork` und den Viewer `spork-app`, die Hinweise zu den Rust-Bibliotheken jedes Programms (`cargo-about`, Job „notices“) und dieselben Lizenztexte wie die Vorabversion (`packaging/licenses.sh`). `README.txt` sagt, was welches Programm kann (`packaging/test/`). Abnahmetest: Die CI ruft aus dem fertigen Paket `spork --version`, `template list`, `info`, `render`, `impose` und `spork-app --check` auf allen vier Zielen auf, unter Linux zusätzlich `spork --version` und `spork-app --check` aus dem AppImage. **Ab M7d (2026-12-10):** `spork-app` startet die Shell; den Viewer starten `--viewer`, `--check` und eine PDF-Datei als Argument. Die CI ruft zusätzlich `spork-app --startup-report` auf (Linux unter `xvfb`; auf den anderen Systemen ohne Pflicht, weil die Runner keine Grafikkarte haben) und legt `startup-report.json` ins Paket und in die Zusammenfassung des Laufs.
- **Kontingent schonen (festgelegt 2026-12-10, Wunsch des Projektinhabers, ADR-0026):** Arbeitsschritt: Das Actions-Kontingent soll reichen. Eingabe: Ein voller Lauf kostet etwa 102 Jobminuten (Testpaket 53, Bauen und Tests 42, Rest 7), jeder Push auf einen PR wiederholt ihn. Ergebnis: (1) Das Testpaket (`notices`, `spike`) baut `package.yml` nach jedem Merge auf `main`, bei einem PR mit dem Label `package` und von Hand; es gehört nicht zu den Pflicht-Checks. (2) `ci.yml` überspringt Bauen und Testen bei PRs, die nur `docs/`, Markdown im Wurzelordner oder Lizenzdateien ändern; die Pflicht-Checks melden sich trotzdem. (3) Den Rust-Cache schreiben nur Läufe auf `main`. (4) Korrekturen aus dem Review werden gesammelt und einmal pro Runde gepusht. Windows und macOS bleiben bei jedem Code-PR. Abnahmetest: Ein PR ohne Label startet keinen `spike`-Job; ein reiner Doku-PR ist mit allen Pflicht-Checks mergebar, ohne dass gebaut wurde; ein PR mit dem Label `package` liefert die vier Pakete und das AppImage.
- **Mindestversionen (1.5):** Alle macOS-Jobs bauen mit `MACOSX_DEPLOYMENT_TARGET=13.0`, Windows mit dem Ziel `x86_64-pc-windows-msvc`. Die Linux-Untergrenze legt der Toolkit-Spike fest (ADR-013).
- `nightly.yml`: Fuzzing (je Ziel 10 min), große Dateien, vollständiger Render-Diff, Benchmarks mit Verlauf, E2E-Kernfluss auf allen drei Systemen.
- `release.yml` (Tag `v*`): Installer bauen (Windows MSI + NSIS, macOS DMG universal, Linux AppImage + deb + rpm + Flatpak-Manifest), signieren, SBOM (`cargo-cyclonedx`), Prüfsummen, Third-Party-Notices (`cargo-about`), Updater-Manifest, GitHub Release mit Changelog (`git-cliff`).
- **Lizenz-Policy (`deny.toml`):** erlaubt MIT, Apache-2.0, BSD-2/3, ISC, Zlib, MPL-2.0, LGPL-2.1+/3, GPL-3.0, Unicode-3.0, OFL-1.1 (Fonts), BSL-1.0, IJG (libjpeg, ADR-018); **AGPL-3.0 nur** im Crate `spork-sep-worker`; verboten: GPL-2.0-only, nicht-kommerzielle und quellverfügbare Lizenzen, SSPL, proprietär, CIP4-Lizenz.

## 9.6 Definition of Done (jede Aufgabe)
Tests grün inkl. neuer Tests · keine neuen Warnungen · DE+EN-Strings (Fluent; neue sichtbare Texte immer in beiden Sprachen, bekannte englische Lücken schließt der Meilenstein, der den Bereich bearbeitet, ADR-0025) · Doku auf Englisch (ADR-0025) · Doku/Handbuch-Abschnitt aktualisiert (bei Benutzerfunktionen) · Barrierefreiheit (Tastatur, Fokus, Labels) bei UI · Befehl in Registry (Menü/Befehlspalette) bei Aktionen · `docs/STATUS.md` aktualisiert · Commit-Message nach Conventional Commits.

## 9.7 Releases & Versionierung
- SemVer für App; `schema_version` für Jobdateien unabhängig (Migrationen); Ziel-Kadenz nach 1.0: Minor alle 6–8 Wochen, Patch bei Bedarf; Kanäle stable/beta.
- Code-Signierung: Windows über **SignPath Foundation** (kostenlos für OSS, Antrag nötig); macOS **Apple Developer ID + Notarisierung** (99 USD/Jahr – Entscheidung Projektinhaber, siehe Risiken); Linux: Flathub + GPG-signierte Pakete.
- **Vorab-Releases:** 0.1 Technical Preview (nur CLI, nach M6a), 0.5 Alpha (nach M10), 0.9 Beta (nach M13), dann 1.0. Details in 10.7.
- **Manuelle Release-Checkliste** (was sich nicht automatisieren lässt):
  - Acrobat-Preflight der Beispielausgaben auf PDF/X-4;
  - mindestens ein echter RIP- oder Proof-Durchlauf bei einem Beta-Tester;
  - Sichtprüfung von Installer und Erst-Start auf allen drei Systemen.
- **Verteilung:** eigene Downloads, winget, Homebrew-Cask, Flathub. Der Mac App Store entfällt, weil seine Bedingungen als unvereinbar mit der GPL gelten.
- **SignPath** verlangt unter anderem eine OSI-Lizenz, ein bereits veröffentlichtes Projekt und einen nachvollziehbaren automatischen Build. Der Antrag geht also erst nach dem ersten öffentlichen Release.
