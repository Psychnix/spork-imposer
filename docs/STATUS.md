# STATUS

> Höchstens rund 3.000 Token. Älteres wandert nach `docs/status-archive/`. Nach jedem erledigten Aufgabenpunkt aktualisieren.

## Aktuell
- **Meilenstein:** M1 Tech-Spike, Umgebung und Design-Prototyp (Block A, **Opus**) – gestartet 2026-12-06.
- **Gerade:** Abnahmepunkt 1 erreicht; warte auf die Rückmeldung des Projektinhabers (Prüfliste, Prototyp, offene Entscheidungen). M1-PR: #1.
- **Halt:** am Abnahmepunkt 1 (Ende M1) auf den Projektinhaber warten.

## Erledigt
- 2026-12-05 – Fachliche Anforderungen und Tech-Stack erarbeitet, Masterplan erstellt und freigegeben.
- 2026-12-05 – M0: Plan in `docs/plan/` aufgeteilt; `CLAUDE.md`, dieser STATUS, ADR 0001–0012, LICENSE (GPL-3.0), README, `.gitignore`, `.editorconfig`.
- 2026-12-05 – **Review 1 (Fable):** Gesamtplan auf Fehler und Lücken geprüft, neun riskante Annahmen an Quellen nachgeprüft, alles eingearbeitet. Protokoll: `docs/plan/13-review-protokoll.md`. Neu: ADR 0014–0016, Kapitel `07b`, Abschnitte 5.21–5.23, 7.12, 10.7; M1 erweitert, M6 in M6a und M6b geteilt.
- 2026-12-06 – **Oberflächentechnik geändert:** Die Desktop-App wird vollständig in Rust mit nativem GUI-Toolkit gebaut, ohne Web-Engine (ADR-0017, löst ADR-0003, -0007 und -0009 ab). Plan in 00, 03, 04, 07, 08, 09, 10, 11, 12 und in den ADRs angepasst.
- 2026-12-06 – CI-Regel vereinfacht: Das Repo ist öffentlich, die CI läuft bei jedem PR auf Linux, Windows und macOS (9.5); R18 erledigt.
- 2026-12-06 – **Offener Punkt 7 geklärt:** Windows 10 testet der Projektinhaber, macOS ein Mac-Tester, Linux die Cloud-Umgebung und die CI. **Unterstützte Systeme** in 1.5 und 0.2: Windows 10 22H2 und 11, macOS ab 11, Linux-Untergrenze aus dem Toolkit-Spike.
- 2026-12-06 – **Bau ohne CMake geprüft:** Der `vendored`-Build von `qpdf-sys` 0.3.8 (qpdf 12.4.2, zlib, IJG libjpeg 9f) baut hier nur mit der `cc`-Crate in 53 s. Übernommen als ADR-0018 (vorläufig, Bestätigung im M1-Tor); M1, 3.1, 3.2, 3.6, 9.5, R1 angepasst.
- 2026-12-06 – **Cloud-Umgebung** „Spork Imposer“ eingerichtet: eingeschränktes Netz (Paketmanager-Standardliste + `www.ijg.org`), keine Variablen, Setup-Skript für Toolkit-Pakete, xvfb, qpdf-CLI, Rust, nextest, cargo-deny und die persönliche Regel. Beschreibung und Testaufteilung: `docs/dev/umgebung.md`.
- 2026-12-06 – **Workspace-Gerüst** (Sonnet-Subagent, geprüft): alle Crates aus 3.2 als Skelette, `rust-toolchain.toml` (1.100.1), Lints, `clippy.toml` je deterministischem Crate (ADR-0016), `xtask` mit `check-deps` (ADR-0014) und `check-headers`.
- 2026-12-06 – **spork-qpdf:** Quellen im Repo (qpdf 12.4.2, zlib 1.3.2, IJG libjpeg 9f, `vendor/README.md`), Bau mit `cc` ohne CMake (Linux: 50 s Release), cxx-Shim mit `Composer`. Spike: zwei A5-Seiten mit 3 mm Anschnitt auf A3, `qpdf --check` sauber, BBox = MediaBox, Anschnitt im PDFium-Render sichtbar, Ausgabe bitidentisch. Windows/macOS: CI steht aus.
- 2026-12-06 – **CI-Skelett** (`ci.yml`, `deny.toml`, nextest-Profil) selbst geschrieben, weil der Auto-Modus den Start des Sonnet-Subagenten dafür abgelehnt hat. Neu: Job, der die Spike-PDFs der drei Systeme Byte für Byte vergleicht.
- 2026-12-06 – **gen-fixtures v0** (Sonnet-Subagent, geprüft): 11 Fixtures inkl. 1.024 Seiten; QR-Gegenprobe mit PDFium + zxing-cpp: 75 von 75 Seiten richtig.
- 2026-12-06 – **CLI als PDF-Worker** (`spork __worker pdf`) mit neuem Crate `spork-ipc` (ADR-0019). Startkosten Linux: 1,7 ms bis zum Hello, 0,08 ms je Anfrage.
- 2026-12-06 – **Render-Worker** mit PDFium (chromium/8179, `cargo xtask fetch-pdfium` mit SHA-256-Prüfung), Protokoll `render v1` in `spork-render`. Linux: erstes Thumbnail 7–8 ms nach dem Start, alle 1.024 Seiten (256 px) in 0,5–0,7 s. Ergebnis in ADR-0005. Die CI misst auf allen drei Systemen.
- 2026-12-06 – **libzint 2.16.0** (Sonnet-Subagent, geprüft): Quellen im Repo, Bau mit `cc` in 1–2 s, ohne Datei- und Rasterausgabe und ohne eingebettete Schriften (vier eigene Stubs). QR-Module stimmen mit `qrcodegen` überein. Der Spike-Bogen trägt einen QR als Vektorpfad; Gegenprobe mit PDFium + zxing-cpp liest ihn richtig.
- 2026-12-06 – **Toolkit-Spike:** derselbe Mini-Prototyp in egui und Slint (je ein Sonnet-Subagent, geprüft) auf dem gemeinsamen Kern `spikes/spike-core`; Schriften Inter und JetBrains Mono fest eingebunden. Linux ohne GPU: egui 38 fps, erstes Vorschaubild 205–300 ms; Slint 42 fps, 163–239 ms. Ergebnis und Abwägung: ADR-0013 (vorläufig egui). Die CI baut Spike-Pakete für Linux, Windows, macOS (Apple Silicon und Intel) und prüft glibc- bzw. macOS-Untergrenze; Prüfliste für echte Rechner: `spikes/PRUEFLISTE.md`.
- 2026-12-06 – **Linux-Untergrenze** (1.5): glibc ab 2.35, X11 oder Wayland mit libxkbcommon, Vulkan oder OpenGL 3.3 / OpenGL ES 3.0.
- 2026-12-06 – **Repo auf SHA-1 umgezogen:** Das bisherige Repo nutzte SHA-256-Commit-IDs, mit denen `actions/checkout` und der Codex-Review nicht umgehen können. Die Historie wurde unverändert in ein neues Repo gleichen Namens übertragen (nur neue Commit-IDs); das alte Repo ist umbenannt und enthält PR #1–#4. Der M1-PR ist jetzt #1.
- 2026-12-06 – **Review-Befunde in PR #1** behoben: Der Render-Worker lehnt Vorschaubilder über einem IPC-Rahmen ab, statt sich zu beenden; der Slint-Spike prüft den Bundsteg-Bereich und behält die Skalierung je Fenster. Die Linux-Untergrenze nennt jetzt libxkbcommon (ohne sie bricht der Start unter X11 ab). Die Spike-Messung trennt erstes Bild und Worker-Start. `spork-qpdf` schreibt die Ausgabe erst in eine Teildatei daneben und ersetzt das Ziel nur nach vollständigem Schreiben (Plan 6.5, vorgezogen aus M3); ein Ziel, das eine offene Quelle ist, lehnt es ab, weil qpdf Quell-Streams erst beim Schreiben liest.
- 2026-12-06 – **Design-Prototyp** (Sonnet-Subagent, geprüft): klickbarer Prototyp in egui (`prototype/`, `spork-prototype`) mit Beispielauftrag, Bogenansicht mit Maßketten, Inspector mit Herkunftssymbolen, Befehlspalette und Tastaturbedienung; 32 Tests, acht Bild-Snapshots. Die CI legt ihn in die Spike-Pakete; die Prüfliste hat dafür einen eigenen Abschnitt. Lücken: Spec Abschnitt 10.
- 2026-12-06 – **CI grün auf allen drei Systemen;** mit Cache dauert ein Lauf 7 min 43 s, ohne Cache unter Windows 34 min. Ergebnisse in den ADRs: 0004, 0005, 0014 und 0018 akzeptiert (0005 mit offener macOS-Untergrenze); Bild-Snapshots stimmen auf allen Systemen überein; Spike-PDFs bytegleich. Entscheidungstor ausgewertet, soweit ohne echte Rechner möglich (ADR-0013).
- 2026-12-07 – **Gestaltungsvorschläge des Projektinhabers** geprüft und eingearbeitet: Richtung „Neutrales Pult“ (unbunte Flächen), Akzentfarbe getrennt vom Thema (acht Farben; Smaragdgrün und Koralle zunächst verworfen, weil sie Statusfarben gleichen), zehn Anforderungen U1–U10 mit Abnahmetests in `docs/specs/ui-vorschlaege.md`, eingearbeitet in Kap. 07/07b, Token-Werte in `docs/specs/design-prototyp.md`, vier neue Glossarbegriffe.
- 2026-12-07 – **Statusfarben weichen der Akzentfarbe aus** (Wunsch des Projektinhabers): Smaragdgrün und Koralle sind wieder aufgenommen, es gibt zehn Akzentfarben. Ähnelt die aktive Akzentfarbe einer Statusfarbe (ΔE00 unter 10), gilt für diese ein festes Ausweichpaar: Smaragdgrün → Erfolg gelbgrün, Koralle → Fehler himbeerrot, Hellblau → Hinweis violett, Ocker → Warnung orange. Hellblau und Ocker kamen dazu, weil die Nachmessung mit CIEDE2000 sie so nah zeigt wie Koralle. Regel und Werte: `docs/specs/ui-vorschlaege.md` 3.1 und U11, `docs/specs/design-prototyp.md` Abschnitt 2; drei neue Glossarbegriffe.
- 2026-12-07 – **Review-Befund in PR #1:** Die Spike-Messung `--bench` endet jetzt mit Exit-Code 1, wenn die Vorschaubilder nicht laden oder die Messung vor dem letzten Bild beginnt; vorher bestand ein kaputtes Paket den CI-Schritt.
- 2026-12-06 – **Toolkit egui** (Entscheidung des Projektinhabers am Abnahmepunkt 1, ADR-0013 akzeptiert): Auf dem Windows-Rechner des Projektinhabers (GTX 1060) laufen beide Kandidaten maximiert mit 60 fps. Slint startet schneller, egui läuft dafür auf allen Systemen, auch ohne OpenGL-Treiber. Das erste Vorschaubild verfehlt bei beiden 300 ms (egui 628–899 ms); das ist Aufgabe für M7. Der Slint-Spike ist entfernt.
- 2026-12-06 – **macOS-Untergrenze 13** (Entscheidung des Projektinhabers): Die vorgebauten PDFium-Binaries verlangen macOS 13. Deployment-Target 13.0 in `.cargo/config.toml` und CI; 0.2, 1.5, 9 und ADR-0005 angepasst.
- 2026-12-06 – **`SECURITY.md`** (DE/EN): Meldung über GitHubs privates Melden von Sicherheitslücken, das im Repo eingeschaltet ist.

## Abweichungen vom Plan
- Fable war nicht eingeplant. Das Review lief auf ausdrücklichen Wunsch des Projektinhabers; die Modellregel in 10.5 ist entsprechend ergänzt.
- Oberfläche nativ in Rust statt Tauri + React (Entscheidung des Projektinhabers, ADR-0017). Das Toolkit (egui oder Slint) wählt der Toolkit-Spike in M1 (ADR-013); M1 wächst dadurch von L auf XL.
- Native Abhängigkeiten (qpdf, zlib, libjpeg, libzint) werden mit der `cc`-Crate statt über CMake gebaut; libjpeg (IJG) ersetzt libjpeg-turbo (ADR-0018).
- `SECURITY.md` aus M13 (Kap. 11) vorgezogen, weil das Repo schon öffentlich ist.
- macOS ab 13 statt ab 11 (1.5), weil die vorgebauten PDFium-Binaries macOS 13 verlangen (ADR-0005, Entscheidung des Projektinhabers).
- Toolkit-Spike in `spikes/` (je Kandidat ein Crate plus gemeinsamer Kern) statt je einer Crate `spork-app` pro Kandidat: So bleibt `app/` frei für die gewählte App, und beide Kandidaten nutzen dieselbe Logik und Messung.

## Offene Punkte
Zum Abnahmepunkt 1:
- **Design-Prototyp:** Gestaltungsvorschläge sind eingearbeitet; offen ist, ob der Projektinhaber den Prototyp selbst noch kommentiert (Prüfliste Schritte 19–23), und die Standard-Akzentfarbe (vorläufig Hellblau/Dunkelblau; mit Hellblau erscheinen Hinweise im Thema Dunkel violett, `ui-vorschlaege.md` 3.1).
- **Ruleset für `main` aktivieren** (Projektinhaber, GitHub-Einstellungen): Pflicht-Checks Lint, drei Testjobs und „Same bytes“.

Später:
- Bildschirmleser, Tastatur, Tote Tasten und IME auf echten Rechnern mit `spike-egui` und dem Design-Prototyp (Prüfliste Schritte 9–18) – vor der Shell-Spec in M6b.
- Nr. 8: „GPL-3.0 oder später“ bestätigen (vor dem ersten öffentlichen Release).
- Nr. 9: echte, anonymisierte Testaufträge für Abnahmepunkt 2 (vor M5).
- Nr. 10: Zielumgebung für Hotfolder (vor M12).
- Apple-Developer-Account, SignPath-Antrag (vor M13); Beta-Tester (vor M15); Pictogramm-Lizenz (M13); juristische Kurzprüfung des AGPL-Workers (vor M15).

Die vollständige Liste steht in `docs/plan/12-risiken-glossar.md` Abschnitt 12.2.
