# ADR-0017: Native Rust-Oberfläche ohne Web-Engine

## Status
Akzeptiert. Löst ADR-0003, ADR-0007 und ADR-0009 ab. Die Wahl des Toolkits steht in [ADR-0013](0013-gui-toolkit-egui.md) (vorläufig egui).

## Datum
2026-12-06

## Kontext
Bisher war die Desktop-App als Web-Oberfläche geplant: Tauri v2 mit React und TypeScript, auf Linux in WebKitGTK, mit Electron als Rückfall. Daraus ergaben sich mehrere Lasten:
- eine zweite Sprache und ein zweites Ökosystem neben dem Rust-Kern (TypeScript, pnpm, generierte Bindings);
- drei verschiedene Web-Engines, eine je System, mit eigenen Darstellungs- und Leistungsrisiken (R2, R15);
- ein Rückfall auf ein mitgeliefertes Chromium, das der Projektinhaber für das Produkt ablehnt.

Der Kern (Engine, PDF, Session, CLI, Dienst) ist ohnehin vollständig Rust (ADR-0002).

## Entscheidung
Die Desktop-App wird **vollständig in Rust** mit einem **nativen GUI-Toolkit** gebaut. Es gibt keine eingebettete Web-Engine, keinen Webview, kein Electron und kein TypeScript im Produkt.

Das Toolkit wird im **Toolkit-Spike in M1** gewählt (Ergebnis: ADR-013). Kandidaten:
- **egui** (eframe, MIT/Apache-2.0) mit `egui_dock` (MIT) für das Docking. Laut Doku bringt es mehrere native Fenster (Viewports), Bedienhilfen über AccessKit und eine Testschnittstelle (`egui_kittest`) mit.
- **Slint** (Lizenz GPL-3.0 oder eigene Lizenzen) mit deklarativer Oberflächenbeschreibung. Laut Doku ebenfalls mit AccessKit und Testschnittstelle. Docking müsste selbst gebaut werden. Unter GPL-3.0-only stünde die ausgelieferte App faktisch unter GPL-3.0; das ist mit ADR-0001 vereinbar, wird im Spike aber ausdrücklich bewertet.

Für den Spike gelten die Kriterien des Entscheidungstors in M1: Bildrate des Canvas, Zeit bis zum ersten Bild, zweites Fenster, Screenreader und Tastatur, Texteingabe (IME, Dead Keys), HiDPI, Lizenz.

## Konsequenzen
- **Eine Sprache:** UI, Kern, CLI und Dienst sind Rust. Es gibt keine Bindings-Generierung, kein pnpm und keine JavaScript-Lizenzliste.
- **Session im selben Prozess:** Die Oberfläche ruft die Session-Schnittstelle (ADR-0015) direkt im App-Prozess auf, über Kanäle zu einem Session-Thread. Socket und spätere REST-API bleiben Adapter für Dienst und Automatisierung. Die Prozessregel aus ADR-0014 gilt unverändert.
- **Bogenansicht:** Kacheln aus den Render-Workern werden als GPU-Texturen gezeichnet, Vektor-Overlays mit dem Zeichen-API des Toolkits bzw. `wgpu`. Ein eigenes URL-Schema und der Bitmap-Transport über eine Web-Brücke entfallen.
- **Canvas-Kern** wird eine eigene Rust-Crate (`spork-canvas`) ohne Toolkit-Abhängigkeit: Koordinaten, Szenengraph, Treffertest, Snapping, Geste → Befehl.
- **Oberflächentests:** Testschnittstelle des Toolkits (Abfragen über den Bedienhilfen-Baum), Bild-Snapshots je Panel und Zustand, eine Komponenten-Galerie als eigenes Programm. Playwright, Storybook und WebdriverIO entfallen.
- **Barrierefreiheit** hängt an der Reife von AccessKit im gewählten Toolkit. Das wird ein eigenes Kriterium im M1-Tor und ein eigenes Risiko (R24).
- **Bausteine**, die Web-Bibliotheken fertig liefern (Docking, Feldkomponenten, Befehlspalette), entstehen teilweise selbst. Das betrifft vor allem Block B (Sonnet); die Specs aus M6b müssen dafür genauer werden.
- **Design-Prototyp** (7.12) entsteht im gewählten Toolkit; die CI baut ihn für alle drei Systeme.
- Fluent bleibt (ADR-0008), jetzt nur über `fluent-rs`.

## Alternativen/Fallback
- **Tauri mit Web-Oberfläche** (ADR-0003): verworfen, siehe Kontext.
- **Electron:** ausgeschlossen.
- Scheitert ein Kandidat am M1-Tor, wird der andere gewählt. Scheitern beide, entscheidet der Projektinhaber am Abnahmepunkt 1, welche Abstriche er hinnimmt (z. B. Barrierefreiheit zunächst über das Struktur-Panel). Eine Web-Engine bleibt ausgeschlossen.

## Verweise
- [03-architektur.md](../plan/03-architektur.md) (3.1–3.5)
- [07-ui-ux.md](../plan/07-ui-ux.md) (7.12)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md) (9.1)
- [10-meilensteine.md](../plan/10-meilensteine.md) (M1, M6b, M7–M8)
- [12-risiken-glossar.md](../plan/12-risiken-glossar.md) (R2, R15, R24)
